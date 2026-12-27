use super::{game_win64_dir, is_game_client_running, OpError, PAK_NAME};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::ffi::c_void;
use std::fs::File;
use std::io::{self, ErrorKind, Write};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

const REPOSITORY: &str = "Kiroinotcool/silver-palace-viet-hoa";
const MAX_METADATA_BYTES: u64 = 256 * 1024;
const MAX_PAK_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}

struct PakRelease {
    version: String,
    size: u64,
    sha256: String,
}

impl PakRelease {
    fn from_json(bytes: &[u8]) -> Result<Self, OpError> {
        let release: Release = serde_json::from_slice(bytes).map_err(|err| {
            OpError::Message(format!("Thông tin release GitHub không hợp lệ: {err}"))
        })?;
        let version = release.tag_name;
        let valid_version = version.strip_prefix('v').is_some_and(|number| {
            let parts: Vec<_> = number.split('.').collect();
            (2..=3).contains(&parts.len())
                && parts
                    .iter()
                    .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        });
        if !valid_version {
            return Err(OpError::Message(
                "Release mới nhất có số phiên bản không hợp lệ.".into(),
            ));
        }

        let asset = release
            .assets
            .into_iter()
            .find(|asset| {
                asset.name == PAK_NAME
                    && asset.state == "uploaded"
                    && (1..MAX_PAK_BYTES).contains(&asset.size)
            })
            .ok_or_else(|| OpError::Message(format!("Release {version} thiếu file {PAK_NAME}.")))?;
        let sha256 = asset
            .digest
            .as_deref()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .filter(|digest| {
                digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            .ok_or_else(|| OpError::Message(format!("Release {version} thiếu mã SHA-256 hợp lệ.")))?
            .to_ascii_lowercase();

        Ok(Self {
            version,
            size: asset.size,
            sha256,
        })
    }
}

pub(super) fn update_latest(game_dir: &Path) -> Result<String, OpError> {
    if is_game_client_running() {
        return Err(OpError::GameRunning);
    }
    let directory = game_win64_dir(game_dir);
    if !directory.is_dir() {
        return Err(OpError::Message(format!(
            "Không tìm thấy thư mục game: {}",
            directory.display()
        )));
    }
    update_from_github(&directory, is_game_client_running)
}

fn update_from_github(
    directory: &Path,
    game_running: impl FnOnce() -> bool,
) -> Result<String, OpError> {
    let mut metadata = Vec::new();
    download(
        "api.github.com",
        &format!("/repos/{REPOSITORY}/releases/latest"),
        "application/vnd.github+json",
        MAX_METADATA_BYTES,
        &mut metadata,
    )?;
    let release = PakRelease::from_json(&metadata)?;
    let updated = install_verified_pak(directory, &release, game_running, |file| {
        download(
            "github.com",
            &format!(
                "/{REPOSITORY}/releases/download/{}/{PAK_NAME}",
                release.version
            ),
            "application/octet-stream",
            release.size,
            file,
        )
    })?;
    if updated {
        Ok(format!("Đã cập nhật file .pak lên {}.", release.version))
    } else {
        Ok(format!("File .pak đã ở bản mới nhất {}.", release.version))
    }
}

fn install_verified_pak(
    directory: &Path,
    release: &PakRelease,
    game_running: impl FnOnce() -> bool,
    fetch: impl FnOnce(&mut File) -> Result<(), OpError>,
) -> Result<bool, OpError> {
    let destination = directory.join(PAK_NAME);
    if matches_release(&destination, release).map_err(file_error)? {
        return Ok(false);
    }

    let mut staged = tempfile::Builder::new()
        .prefix(".silver-palace-pak-")
        .suffix(".tmp")
        .tempfile_in(directory)
        .map_err(file_error)?;
    fetch(staged.as_file_mut())?;
    staged.as_file().sync_all().map_err(file_error)?;
    if !matches_release(staged.path(), release).map_err(file_error)? {
        return Err(OpError::Message(format!(
            "File tải về không khớp kích thước hoặc SHA-256 của {}.",
            release.version
        )));
    }
    if game_running() {
        return Err(OpError::GameRunning);
    }
    staged
        .persist(&destination)
        .map_err(|err| file_error(err.error))?;
    Ok(true)
}

fn matches_release(path: &Path, release: &PakRelease) -> io::Result<bool> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    };
    if file.metadata()?.len() != release.size {
        return Ok(false);
    }
    let mut sha256 = Sha256::new();
    io::copy(&mut file, &mut sha256)?;
    Ok(format!("{:x}", sha256.finalize()) == release.sha256)
}

fn file_error(err: io::Error) -> OpError {
    if err.kind() == ErrorKind::PermissionDenied {
        OpError::PermissionDenied
    } else {
        OpError::Message(format!("Lỗi ghi hoặc kiểm tra file .pak: {err}"))
    }
}

struct HttpHandle(*mut c_void);

impl HttpHandle {
    fn checked(handle: *mut c_void) -> windows::core::Result<Self> {
        if handle.is_null() {
            Err(windows::core::Error::from_win32())
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for HttpHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn network_error(err: windows::core::Error) -> OpError {
    OpError::Message(format!("Không thể tải dữ liệu từ GitHub: {err}"))
}

fn download(
    host: &str,
    path: &str,
    accept: &str,
    limit: u64,
    output: &mut impl Write,
) -> Result<(), OpError> {
    let host = HSTRING::from(host);
    let path = HSTRING::from(path);
    let headers: Vec<u16> = format!("Accept: {accept}\r\nCache-Control: no-cache\r\n")
        .encode_utf16()
        .collect();
    unsafe {
        let session = HttpHandle::checked(WinHttpOpen(
            w!("SilverPalaceManager"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))
        .map_err(network_error)?;
        WinHttpSetTimeouts(session.0, 5000, 5000, 10000, 30000).map_err(network_error)?;
        let connection =
            HttpHandle::checked(WinHttpConnect(session.0, PCWSTR(host.as_ptr()), 443, 0))
                .map_err(network_error)?;
        let request = HttpHandle::checked(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))
        .map_err(network_error)?;
        WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0).map_err(network_error)?;
        WinHttpReceiveResponse(request.0, null_mut()).map_err(network_error)?;

        let mut status = 0u32;
        let mut status_len = std::mem::size_of_val(&status) as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut status_len,
            null_mut(),
        )
        .map_err(network_error)?;
        if status != 200 {
            return Err(OpError::Message(format!("GitHub trả về HTTP {status}.")));
        }

        let mut buffer = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            )
            .map_err(network_error)?;
            if read == 0 {
                return Ok(());
            }
            total += u64::from(read);
            if total > limit {
                return Err(OpError::Message(
                    "Dữ liệu tải từ GitHub vượt quá kích thước dự kiến.".into(),
                ));
            }
            output
                .write_all(&buffer[..read as usize])
                .map_err(file_error)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const NEW_PAK: &[u8] = b"new pak";

    #[test]
    #[ignore = "requires network access to public GitHub Releases"]
    fn github_latest_download_passes_verification() {
        let directory = tempfile::tempdir().unwrap();
        let installed = update_from_github(directory.path(), || false).unwrap();
        println!("{installed}");
        assert!(installed.starts_with("Đã cập nhật file .pak"));
        assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
        assert!(directory.path().join(PAK_NAME).is_file());
    }

    #[test]
    fn github_metadata_selects_the_pak_with_its_digest() {
        let sha256 = format!("{:x}", Sha256::digest(NEW_PAK));
        let json = serde_json::json!({
            "tag_name": "v1.0",
            "assets": [
                {"name": "launcher.exe", "state": "uploaded", "size": 12, "digest": null},
                {"name": PAK_NAME, "state": "uploaded", "size": 7, "digest": format!("sha256:{sha256}")}
            ]
        });
        let release = PakRelease::from_json(&serde_json::to_vec(&json).unwrap()).unwrap();
        assert_eq!(release.version, "v1.0");
        assert_eq!(release.size, NEW_PAK.len() as u64);
        assert_eq!(release.sha256, sha256);

        let mut missing_digest = json;
        missing_digest["assets"][1]["digest"] = serde_json::Value::Null;
        assert!(PakRelease::from_json(&serde_json::to_vec(&missing_digest).unwrap()).is_err());
    }

    #[test]
    fn update_replaces_only_the_pak_after_verification() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path();
        let pak = path.join(PAK_NAME);
        let loader = path.join(super::super::LOADER_DLL);
        fs::write(&pak, b"old pak").unwrap();
        fs::write(&loader, b"existing loader").unwrap();
        let release = PakRelease {
            version: "v1.1".into(),
            size: NEW_PAK.len() as u64,
            sha256: format!("{:x}", Sha256::digest(NEW_PAK)),
        };

        let bad_download = install_verified_pak(
            path,
            &release,
            || false,
            |file| file.write_all(b"bad pak").map_err(file_error),
        );
        assert!(matches!(bad_download, Err(OpError::Message(_))));
        assert_eq!(fs::read(&pak).unwrap(), b"old pak");

        let game_started = install_verified_pak(
            path,
            &release,
            || true,
            |file| file.write_all(NEW_PAK).map_err(file_error),
        );
        assert_eq!(game_started, Err(OpError::GameRunning));
        assert_eq!(fs::read(&pak).unwrap(), b"old pak");

        let updated = install_verified_pak(
            path,
            &release,
            || false,
            |file| file.write_all(NEW_PAK).map_err(file_error),
        );
        assert_eq!(updated, Ok(true));
        assert_eq!(fs::read(&pak).unwrap(), NEW_PAK);
        assert_eq!(fs::read(&loader).unwrap(), b"existing loader");
        assert_eq!(fs::read_dir(path).unwrap().count(), 2);
        assert_eq!(
            install_verified_pak(path, &release, || false, |_| panic!("already current")),
            Ok(false)
        );
    }
}
