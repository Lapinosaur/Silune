use ring::digest::{digest, SHA256};
use serde::Deserialize;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

const APP: &str = "Silune.exe";
const SUMS: &str = "SHA256SUMS.txt";
const HELPER: &str = "Silune.Update.exe";
const LIMIT: usize = 32 * 1024 * 1024;
const TOKEN: &str = "SILUNE_UPDATE_HEALTH_TOKEN";
fn error(message: &str) -> io::Error {
    io::Error::other(message)
}

fn valid_repo(repo: &str) -> bool {
    let parts: Vec<_> = repo.split('/').collect();
    parts.len() == 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && *p != "."
                && *p != ".."
                && p.len() <= 100
                && p.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        })
}
pub(crate) fn repository() -> Option<&'static str> {
    option_env!("SILUNE_UPDATE_REPOSITORY").filter(|r| valid_repo(r))
}

pub(crate) fn install_path() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Install::for_exe(&exe, APP).ok()?;
    let path = exe.to_str()?;
    Some(match path.strip_prefix(r"\\?\UNC\") {
        Some(network) => format!(r"\\{network}"),
        None => path.trim_start_matches(r"\\?\").to_owned(),
    })
}

pub(crate) fn newer_release(tag: &str) -> bool {
    newer_than(tag, env!("CARGO_PKG_VERSION"))
}
pub(crate) fn newer_than(tag: &str, installed: &str) -> bool {
    version(tag)
        .zip(version(installed))
        .is_some_and(|(next, current)| next > current)
}

fn version(tag: &str) -> Option<[u32; 3]> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next()?;
        if part.is_empty()
            || !part.bytes().all(|c| c.is_ascii_digit())
            || (part.len() > 1 && part.starts_with('0'))
        {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}
#[derive(Deserialize)]
struct Metadata {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}
#[derive(Clone)]
pub(crate) struct Release {
    pub tag: String,
    pub notes: String,
    base: String,
}
impl Release {
    pub(crate) fn cached(repo: &str, tag: String, notes: String) -> Option<Self> {
        if !valid_repo(repo) || !newer_release(&tag) {
            return None;
        }
        Some(Self {
            base: format!("https://github.com/{repo}/releases/download/{tag}"),
            tag,
            notes,
        })
    }
}
fn parse(repo: &str, current: &str, bytes: &[u8]) -> io::Result<Option<Release>> {
    if !valid_repo(repo) {
        return Err(error("Invalid release repository."));
    }
    let m: Metadata = serde_json::from_slice(bytes)?;
    if m.draft || m.prerelease {
        return Ok(None);
    }
    let newer = version(&m.tag_name).ok_or_else(|| error("Invalid release version."))?;
    if newer <= version(current).ok_or_else(|| error("Invalid installed version."))? {
        return Ok(None);
    }
    let base = format!("https://github.com/{repo}/releases/download/{}", m.tag_name);
    for name in [APP, SUMS] {
        let mut assets = m.assets.iter().filter(|a| a.name == name);
        if assets
            .next()
            .is_none_or(|a| a.browser_download_url != format!("{base}/{name}"))
            || assets.next().is_some()
        {
            return Err(error(
                "Expected one executable and one checksum file from this release.",
            ));
        }
    }
    Ok(Some(Release {
        tag: m.tag_name,
        notes: m
            .body
            .unwrap_or_default()
            .chars()
            .take(8192)
            .collect::<String>()
            .trim()
            .to_owned(),
        base,
    }))
}
fn fetch(url: &str, limit: usize) -> io::Result<Vec<u8>> {
    #[cfg(test)]
    let fixture_url = std::env::var("SILUNE_TEST_RELEASE_URL")
        .ok()
        .and_then(|base| {
            if !base.starts_with("https://127.0.0.1:") {
                return None;
            }
            match url {
                "https://api.github.com/repos/test/repo/releases/latest" => {
                    Some(format!("{base}/latest"))
                }
                _ => url
                    .strip_prefix("https://github.com/test/repo/releases/download/v9.0.0/")
                    .map(|asset| format!("{base}/valid/{asset}")),
            }
        });
    #[cfg(test)]
    let url = fixture_url.as_deref().unwrap_or(url);
    let mut dir = [0u16; 32768];
    let count = unsafe { GetSystemDirectoryW(Some(&mut dir)) } as usize;
    if count == 0 || count >= dir.len() {
        return Err(io::Error::last_os_error());
    }
    let curl = PathBuf::from(String::from_utf16_lossy(&dir[..count])).join("curl.exe");
    let mut request = Command::new(curl);
    request.arg("--disable");
    #[cfg(test)]
    if let Some(certificate) = std::env::var_os("SILUNE_TEST_TLS_CERTIFICATE") {
        // The disposable test CA has no revocation server.
        request
            .arg("--ssl-revoke-best-effort")
            .arg("--cacert")
            .arg(certificate);
    }
    let mut child = request
        .args([
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--location",
            "--max-redirs",
            "4",
            "--fail",
            "--silent",
            "--max-time",
            "60",
            "--user-agent",
            "Silune-Updater",
            "--max-filesize",
            &limit.to_string(),
            "--",
            url,
        ])
        .creation_flags(0x08000000)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes);
    if read.is_err() || bytes.len() > limit {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error(
            "Release download exceeded its limit or was interrupted.",
        ));
    }
    if !child.wait()?.success() {
        return Err(error("Could not download the release over HTTPS."));
    }
    Ok(bytes)
}
pub(crate) fn check(repo: &str) -> io::Result<Option<Release>> {
    if !valid_repo(repo) {
        return Err(error("Invalid release repository."));
    }
    parse(
        repo,
        env!("CARGO_PKG_VERSION"),
        &fetch(
            &format!("https://api.github.com/repos/{repo}/releases/latest"),
            1024 * 1024,
        )?,
    )
}
fn checksum(bytes: &[u8]) -> io::Result<String> {
    let content = std::str::from_utf8(bytes).map_err(io::Error::other)?;
    let mut entries = content.lines().filter_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        (matches!(name.trim_start(), "Silune.exe" | "*Silune.exe")).then_some(hash)
    });
    let hash = entries
        .next()
        .ok_or_else(|| error("Silune.exe is missing from SHA256SUMS.txt."))?;
    if entries.next().is_some() || hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err(error("Invalid SHA-256 checksum."));
    }
    Ok(hash.to_ascii_lowercase())
}
fn hash(data: &[u8]) -> String {
    digest(&SHA256, data)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
fn write_new(path: &Path, data: &[u8]) -> io::Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(data)?;
    file.sync_all()
}
fn nonce() -> io::Result<String> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| error("Could not initialize update transaction."))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
struct Install {
    root: PathBuf,
    cache: PathBuf,
}
impl Install {
    fn for_exe(exe: &Path, name: &str) -> io::Result<Self> {
        if !exe
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
        {
            return Err(error(
                "Keep the portable executable named Silune.exe to install updates.",
            ));
        }
        let root = exe
            .parent()
            .ok_or_else(|| error("Missing installation directory."))?
            .to_owned();
        Ok(Self {
            cache: root.join(".silune-update"),
            root,
        })
    }
    fn guard(&self) -> io::Result<File> {
        fs::create_dir_all(&self.cache)?;
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .share_mode(0)
            .open(self.cache.join("lock"))
    }
    fn replace_data(&self, dest: &Path, data: &[u8]) -> io::Result<()> {
        let temp = self.cache.join(nonce()?);
        let result = (|| {
            write_new(&temp, data)?;
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                match fs::rename(&temp, dest) {
                    Err(err)
                        if matches!(err.raw_os_error(), Some(5 | 32 | 33))
                            && dest == self.target()
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    result => return result,
                }
            }
        })();
        if result.is_err() {
            let _ = fs::remove_file(temp);
        }
        result
    }
    fn journal(&self) -> PathBuf {
        self.cache.join("installing")
    }
    fn backup(&self) -> PathBuf {
        self.cache.join("previous.exe")
    }
    fn target(&self) -> PathBuf {
        self.root.join(APP)
    }
    fn helper(&self) -> PathBuf {
        self.cache.join(HELPER)
    }
    fn staged(&self, expected: &str) -> io::Result<PathBuf> {
        if expected.len() != 64 || !expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(error("Invalid staged checksum."));
        }
        Ok(self.cache.join(format!("pending-{expected}.exe")))
    }
    fn candidate(&self, expected: &str) -> io::Result<PathBuf> {
        let path = self.staged(expected)?;
        Ok(if path.exists() {
            path
        } else {
            self.cache.join("pending.exe")
        })
    }
    fn restore(&self) -> io::Result<()> {
        self.replace_data(&self.target(), &fs::read(self.backup())?)?;
        fs::remove_file(self.journal())
    }
}
pub(crate) fn prepare(release: &Release) -> io::Result<String> {
    let install = Install::for_exe(&std::env::current_exe()?, APP)?;
    let expected = checksum(&fetch(&format!("{}/{}", release.base, SUMS), 64 * 1024)?)?;
    let data = fetch(&format!("{}/{}", release.base, APP), LIMIT)?;
    if hash(&data) != expected {
        return Err(error(
            "The downloaded executable failed SHA-256 verification.",
        ));
    }
    let _lock = install.guard()?;
    if install.journal().exists() {
        return Err(error("Previous update recovery is still pending."));
    }
    install.replace_data(&install.staged(&expected)?, &data)?;
    Ok(expected)
}
fn spawn_helper(install: &Install, mode: &str, expected: &str) -> io::Result<()> {
    let _guard = install.guard()?;
    if mode == "--install-update" {
        if hash(&fs::read(install.candidate(expected)?)?) != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "The staged update has changed. Download it again.",
            ));
        }
        install.replace_data(&install.helper(), &fs::read(install.target())?)?;
    }
    Command::new(install.helper())
        .args([mode, &std::process::id().to_string(), expected])
        .spawn()?;
    Ok(())
}
pub(crate) fn restart(expected: &str) -> io::Result<()> {
    spawn_helper(
        &Install::for_exe(&std::env::current_exe()?, APP)?,
        "--install-update",
        expected,
    )
}
fn wait_parent(pid: u32) -> io::Result<()> {
    use windows::Win32::{
        Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, WAIT_OBJECT_0},
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(process) => {
                let closed = WaitForSingleObject(process, 30000) == WAIT_OBJECT_0;
                let _ = CloseHandle(process);
                if !closed {
                    return Err(error("Close Silune before updating."));
                }
            }
            Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => {}
            Err(e) => return Err(io::Error::other(e)),
        }
    }
    Ok(())
}
fn run_helper(install: &Install, mode: &str, expected: &str) -> io::Result<()> {
    let _lock = install.guard()?;
    if mode == "--recover-update" {
        if install.journal().exists() {
            install.restore()?;
        }
        Command::new(install.target()).spawn()?;
        return Ok(());
    }
    if install.journal().exists() {
        return Err(error("An interrupted update needs recovery."));
    }
    let outcome = apply(install, expected);
    if outcome.is_err() && !install.journal().exists() {
        Command::new(install.target()).spawn()?;
    }
    outcome
}
fn apply(install: &Install, expected: &str) -> io::Result<()> {
    let staged = install.candidate(expected)?;
    let data = fs::read(&staged)?;
    if data.len() > LIMIT || hash(&data) != expected {
        return Err(error("Staged executable failed SHA-256 verification."));
    }
    let token = nonce()?;
    install.replace_data(&install.backup(), &fs::read(install.target())?)?;
    install.replace_data(&install.journal(), token.as_bytes())?;
    if let Err(e) = install.replace_data(&install.target(), &data) {
        fs::remove_file(install.journal())?;
        return Err(e);
    }
    let ack = install.cache.join(format!("ready-{token}"));
    let healthy = (|| -> io::Result<bool> {
        let mut child = Command::new(install.target()).env(TOKEN, &token).spawn()?;
        let deadline = Instant::now() + Duration::from_secs(45);
        while Instant::now() < deadline {
            if child.try_wait()?.is_some() {
                return Ok(false);
            }
            if ack.is_file() {
                return Ok(true);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        child.kill()?;
        child.wait()?;
        Ok(false)
    })();
    if healthy.unwrap_or(false) {
        fs::remove_file(install.journal())?;
    } else {
        install.restore()?;
        return Err(error(
            "Silune could not finish startup. The previous version was restored.",
        ));
    }
    let _ = fs::remove_file(ack);
    let _ = fs::remove_file(staged);
    Ok(())
}
pub(crate) fn startup() -> io::Result<bool> {
    let exe = std::env::current_exe()?;
    let args: Vec<_> = std::env::args().skip(1).collect();
    let helper_location = exe.file_name().and_then(|s| s.to_str()) == Some(HELPER)
        && exe
            .parent()
            .and_then(Path::file_name)
            .and_then(|n| n.to_str())
            == Some(".silune-update");
    let helper_command = matches!(
        args.first().map(String::as_str),
        Some("--install-update" | "--recover-update")
    );
    if helper_command || helper_location {
        if !helper_location {
            return Err(error("Invalid update helper location."));
        }
        let root = exe
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| error("Missing installation directory."))?;
        let install = Install::for_exe(&root.join(APP), APP)?;
        if args.is_empty() {
            if install.journal().exists() {
                run_helper(&install, "--recover-update", "")?;
            }
            return Ok(true);
        }
        if !helper_command || args.len() != 3 {
            return Err(error("Invalid update helper arguments."));
        }
        wait_parent(args[1].parse().map_err(io::Error::other)?)?;
        run_helper(&install, &args[0], &args[2])?;
        return Ok(true);
    }
    let Ok(install) = Install::for_exe(&exe, APP) else {
        return Ok(false);
    };
    if install.journal().exists() && health_token(&install).is_none() {
        spawn_helper(&install, "--recover-update", "")?;
        return Ok(true);
    }
    Ok(false)
}
fn health_token(install: &Install) -> Option<String> {
    let token = std::env::var(TOKEN).ok()?;
    (token.len() == 32
        && token.bytes().all(|c| c.is_ascii_hexdigit())
        && fs::read_to_string(install.journal()).ok()? == token)
        .then_some(token)
}
pub(crate) fn confirm_startup() {
    if std::env::var_os(TOKEN).is_none() {
        return;
    }
    let Ok(install) = std::env::current_exe().and_then(|p| Install::for_exe(&p, APP)) else {
        return;
    };
    if let Some(token) = health_token(&install) {
        let _ = write_new(&install.cache.join(format!("ready-{token}")), b"ready");
    }
    std::env::remove_var(TOKEN);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn release() -> serde_json::Value {
        let base = "https://github.com/owner/app/releases/download/v1.2.3";
        serde_json::json!({"tag_name":"v1.2.3","draft":false,"prerelease":false,
            "assets":[{"name":APP,"browser_download_url":format!("{base}/{APP}")},
                      {"name":SUMS,"browser_download_url":format!("{base}/{SUMS}")}]})
    }
    #[test]
    fn accepts_only_a_new_stable_release_with_exact_repository_assets() {
        let parse_release =
            |m: &serde_json::Value, v| parse("owner/app", v, &serde_json::to_vec(m).unwrap());
        for v in ["1.2.3", "2.0.0"] {
            assert!(parse_release(&release(), v).unwrap().is_none());
        }
        assert_eq!(
            parse_release(&release(), "1.2.2").unwrap().unwrap().tag,
            "v1.2.3"
        );
        for flag in ["draft", "prerelease"] {
            let mut metadata = release();
            metadata[flag] = true.into();
            assert!(parse_release(&metadata, "1.0.0").unwrap().is_none())
        }
        for tag in ["01.2.3", "v1.2.3-rc1", "1.2.3/../../x", "1.2", "+1.2.3"] {
            assert!(version(tag).is_none())
        }
        for repo in ["https://github.com/a/b", "a/..", "a/b?x", "/b", "a/b/c"] {
            assert!(!valid_repo(repo));
        }
        let mut metadata = release();
        metadata["assets"][0]["browser_download_url"] = "https://example.org/Silune.exe".into();
        assert!(parse_release(&metadata, "1.0.0").is_err());
        let mut metadata = release();
        let duplicate = metadata["assets"][0].clone();
        metadata["assets"].as_array_mut().unwrap().push(duplicate);
        assert!(parse_release(&metadata, "1.0.0").is_err());
    }
    #[test]
    fn checksums_require_one_exact_asset_and_64_hex_digits() {
        let expected = hash(b"binary");
        assert_eq!(
            checksum(format!("{} *Silune.exe\r\n", expected.to_uppercase()).as_bytes()).unwrap(),
            expected
        );
        for line in [
            format!("{expected}   Silune.exe.old"),
            format!("{expected} *../Silune.exe"),
            format!("{expected}  Silune.exe\n{expected}  Silune.exe"),
            "deadbeef  Silune.exe".into(),
        ] {
            assert!(checksum(line.as_bytes()).is_err());
        }
    }
    #[test]
    #[ignore = "started by verify_update_transport.py against a temporary loopback TLS endpoint"]
    fn local_release_transport() {
        let base = std::env::var("SILUNE_TEST_RELEASE_URL").unwrap();
        let fixture = |name: &str| Release {
            tag: String::from("v9.0.0"),
            base: format!("{base}/{name}"),
            notes: String::new(),
        };
        let exe = std::env::current_exe().unwrap();
        let install = Install::for_exe(&exe, APP).unwrap();
        let original = fs::read(&exe).unwrap();
        let pending = install.staged(&hash(b"local release candidate")).unwrap();
        assert!(prepare(&fixture("corrupt")).is_err());
        assert!(!pending.exists());
        let expected = prepare(&fixture("valid")).unwrap();
        let staged = fs::read(&pending).unwrap();
        assert_eq!(staged, b"local release candidate");
        assert_eq!(expected, hash(&staged));
        assert!(prepare(&fixture("corrupt")).is_err());
        assert_eq!(fs::read(&pending).unwrap(), staged);
        assert_eq!(fs::read(exe).unwrap(), original);
        assert!(!install.journal().exists());
        crate::package_updates::verify_automatic_download();
    }
    #[test]
    fn interrupted_update_restores_the_previous_bytes_atomically() {
        let root = std::env::temp_dir().join(format!("silune-update-test-{}", nonce().unwrap()));
        fs::create_dir(&root).unwrap();
        let install = Install::for_exe(&root.join(APP), APP).unwrap();
        let guard = install.guard().unwrap();
        assert!(install.guard().is_err());
        install
            .replace_data(&install.target(), b"original")
            .unwrap();
        install
            .replace_data(&install.backup(), &fs::read(install.target()).unwrap())
            .unwrap();
        install
            .replace_data(&install.journal(), b"pending")
            .unwrap();
        install
            .replace_data(&install.target(), b"replacement")
            .unwrap();
        install.restore().unwrap();
        assert_eq!(fs::read(install.target()).unwrap(), b"original");
        assert!(!install.journal().exists());
        drop(guard);
        fs::remove_dir_all(root).unwrap();
    }
}
