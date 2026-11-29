use base64::{engine::general_purpose::STANDARD, Engine};
use prost::Message;
use ring::{digest, signature};
use spki::{der::Decode, ObjectIdentifier, SubjectPublicKeyInfoRef};
use std::{
    fs,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
};

pub const MAX_FILE: usize = 64 * 1024 * 1024;
const MAX_CONTENTS: u64 = 512 * 1024 * 1024;
// Chromium components/crx_file/crx_verifier.cc, production Web Store publisher.
const PUBLISHER: [u8; 32] = [
    0x61, 0xf7, 0xf2, 0xa6, 0xbf, 0xcf, 0x74, 0xcd, 0x0b, 0xc1, 0xfe, 0x24, 0x97, 0xcc, 0x9b, 0x04,
    0x25, 0x4c, 0x65, 0x8f, 0x79, 0xf2, 0x14, 0x53, 0x92, 0x86, 0x7e, 0xa8, 0x36, 0x63, 0x67, 0xcf,
];

#[derive(Message)]
struct Header {
    #[prost(message, repeated, tag = "2")]
    rsa: Vec<Proof>,
    #[prost(message, repeated, tag = "3")]
    ec: Vec<Proof>,
    #[prost(bytes, tag = "10000")]
    signed: Vec<u8>,
}
#[derive(Message)]
struct Proof {
    #[prost(bytes, tag = "1")]
    key: Vec<u8>,
    #[prost(bytes, tag = "2")]
    sig: Vec<u8>,
}
#[derive(Message)]
struct Signed {
    #[prost(bytes, tag = "1")]
    id: Vec<u8>,
}

fn reject(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}
pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|c| (b'a'..=b'p').contains(&c))
}
pub fn store_id(input: &str) -> Option<&str> {
    let input = input.trim();
    if valid_id(input) {
        return Some(input);
    }
    let path = input
        .strip_prefix("https://chromewebstore.google.com/detail/")
        .or_else(|| input.strip_prefix("https://chrome.google.com/webstore/detail/"))?;
    let mut parts = path
        .split(['?', '#'])
        .next()?
        .trim_end_matches('/')
        .split('/');
    let first = parts.next()?;
    let id = parts.next().unwrap_or(first);
    (parts.next().is_none() && !first.is_empty() && valid_id(id)).then_some(id)
}
pub struct Verified<'a> {
    pub id: String,
    key: Vec<u8>,
    zip: &'a [u8],
}
pub fn verify<'a>(data: &'a [u8], store: Option<&str>) -> io::Result<Verified<'a>> {
    if data.len() > MAX_FILE || data.get(..8) != Some(b"Cr24\x03\0\0\0") {
        return Err(reject("Choose a signed CRX3 extension."));
    }
    let n = u32::from_le_bytes(
        data.get(8..12)
            .ok_or(reject("Truncated CRX3 header."))?
            .try_into()
            .unwrap(),
    ) as usize;
    if n > 2 * 1024 * 1024 || n > data.len() - 12 {
        return Err(reject("Invalid CRX3 header length."));
    }
    let header = Header::decode(&data[12..12 + n])?;
    let signed = Signed::decode(header.signed.as_slice())?;
    if signed.id.len() != 16 || header.rsa.len() + header.ec.len() > 16 {
        return Err(reject("Invalid CRX3 identity or proofs."));
    }
    let id: String = signed
        .id
        .iter()
        .flat_map(|b| [char::from(b'a' + (b >> 4)), char::from(b'a' + (b & 15))])
        .collect();
    if store.is_some_and(|s| s != id) {
        return Err(reject(
            "The package does not match the requested extension ID.",
        ));
    }
    let zip = &data[12 + n..];
    let mut signed_bytes = Vec::with_capacity(zip.len() + header.signed.len() + 20);
    signed_bytes.extend_from_slice(b"CRX3 SignedData\0");
    signed_bytes.extend_from_slice(&(header.signed.len() as u32).to_le_bytes());
    signed_bytes.extend_from_slice(&header.signed);
    signed_bytes.extend_from_slice(zip);
    let mut developer = None;
    let mut publisher = false;
    for (rsa, proof) in header
        .rsa
        .iter()
        .map(|p| (true, p))
        .chain(header.ec.iter().map(|p| (false, p)))
    {
        let spki = SubjectPublicKeyInfoRef::from_der(&proof.key)
            .map_err(|_| reject("Invalid CRX3 signing key."))?;
        let algorithm: &dyn signature::VerificationAlgorithm =
            if rsa && spki.algorithm.oid == ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1") {
                &signature::RSA_PKCS1_2048_8192_SHA256
            } else if !rsa
                && spki.algorithm.oid == ObjectIdentifier::new_unwrap("1.2.840.10045.2.1")
                && spki.algorithm.parameters_oid().ok()
                    == Some(ObjectIdentifier::new_unwrap("1.2.840.10045.3.1.7"))
            {
                &signature::ECDSA_P256_SHA256_ASN1
            } else {
                return Err(reject("Unsupported CRX3 signing algorithm."));
            };
        let bits = spki
            .subject_public_key
            .as_bytes()
            .ok_or(reject("Invalid CRX3 public key."))?;
        signature::UnparsedPublicKey::new(algorithm, bits)
            .verify(&signed_bytes, &proof.sig)
            .map_err(|_| reject("The CRX3 signature check failed."))?;
        let hash = digest::digest(&digest::SHA256, &proof.key);
        if hash.as_ref()[..16] == signed.id {
            developer = Some(proof.key.clone());
        }
        publisher |= hash.as_ref() == PUBLISHER;
    }
    if store.is_some() && !publisher {
        return Err(reject("The Web Store publisher proof is missing."));
    }
    let key = developer.ok_or(reject("No valid proof for this extension identity."))?;
    Ok(Verified { id, key, zip })
}

fn relative_path(name: &str) -> io::Result<PathBuf> {
    let mut path = PathBuf::new();
    for part in name.strip_suffix('/').unwrap_or(name).split('/') {
        let stem = part.split('.').next().unwrap().trim_end().to_uppercase();
        let device = matches!(
            stem.as_str(),
            "CON" | "CONIN$" | "CONOUT$" | "PRN" | "AUX" | "NUL" | "CLOCK$"
        ) || ["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p).is_some_and(|n| {
                n.len() == 1 && n.as_bytes()[0].is_ascii_digit() || matches!(n, "¹" | "²" | "³")
            })
        });
        if part.is_empty()
            || part.ends_with([' ', '.'])
            || part.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])
            || part.chars().any(char::is_control)
            || device
        {
            return Err(reject("The package contains an invalid Windows path."));
        }
        path.push(part);
    }
    Ok(path)
}

pub struct Package {
    pub folder: PathBuf,
    pub id: String,
    pub manifest: serde_json::Value,
    keep: bool,
    _lock: fs::File,
}
impl Package {
    /// Call only after the WebView2 profile confirms this ID is not installed.
    pub fn publish(&mut self) -> io::Result<()> {
        let path = self.folder.with_file_name(&self.id);
        if path.exists() {
            fs::remove_dir_all(&path)?;
        }
        fs::rename(&self.folder, &path)?;
        self.folder = path;
        Ok(())
    }
    pub fn installed(&mut self) {
        self.keep = true;
    }
}
pub fn lock(root: &Path, id: &str) -> io::Result<fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    // FILE_FLAG_DELETE_ON_CLOSE keeps the lock tied to the installing process,
    // including when Windows terminates it before the native callback returns.
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(0x04000000)
        .open(root.join(format!("{id}.lock")))
}
impl Drop for Package {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }
}
impl Verified<'_> {
    pub fn extract(self, root: &Path) -> io::Result<Package> {
        let mut archive = zip::ZipArchive::new(Cursor::new(self.zip)).map_err(io::Error::other)?;
        if archive.len() > 25_000 {
            return Err(reject("The package contains too many files."));
        }
        fs::create_dir_all(root)?;
        let lock = lock(root, &self.id)?;
        let folder = root.join(format!("{}.staging", self.id));
        if folder.exists() {
            fs::remove_dir_all(&folder)?;
        }
        fs::create_dir(&folder)?;
        let mut package = Package {
            folder,
            id: self.id,
            manifest: serde_json::Value::Null,
            keep: false,
            _lock: lock,
        };
        let mut remaining = MAX_CONTENTS;
        for i in 0..archive.len() {
            let entry = archive.by_index(i).map_err(io::Error::other)?;
            let relative = relative_path(entry.name())?;
            let kind = entry.unix_mode().unwrap_or(0) & 0o170000;
            if !matches!(kind, 0 | 0o040000 | 0o100000) {
                return Err(reject("Linked extension files are unsupported."));
            }
            if relative.starts_with("_metadata") {
                continue;
            }
            let path = package.folder.join(&relative);
            let size = entry.size();
            if size > remaining || size > MAX_FILE as u64 {
                return Err(reject("The unpacked extension is too large."));
            }
            if entry.is_dir() {
                fs::create_dir_all(path)?;
                continue;
            }
            fs::create_dir_all(path.parent().unwrap())?;
            let mut file = fs::File::create_new(&path)?;
            if io::copy(&mut entry.take(size + 1), &mut file)? != size {
                return Err(reject("Invalid extension asset length."));
            }
            remaining -= size;
        }
        let path = package.folder.join("manifest.json");
        let mut manifest: serde_json::Value = serde_json::from_reader(fs::File::open(&path)?)?;
        if !manifest.is_object()
            || manifest.get("theme").is_some()
            || manifest["manifest_version"] != 3
        {
            return Err(reject("Choose a Manifest V3 browser extension."));
        }
        let key = STANDARD.encode(self.key);
        if manifest
            .get("key")
            .is_some_and(|k| k.as_str() != Some(&key))
        {
            return Err(reject(
                "The manifest key does not match the verified signature.",
            ));
        }
        manifest["key"] = key.into();
        fs::write(path, serde_json::to_vec(&manifest)?)?;
        package.manifest = manifest;
        Ok(package)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FIXTURE: &[u8] = include_bytes!("fixtures/signed.crx");
    #[test]
    fn developer_signature_and_package_identity() {
        assert_eq!(
            verify(FIXTURE, None).unwrap().id,
            "bhjbjhdgbimjbehinljifoimfjlahmpp"
        );
        let mut changed = FIXTURE.to_owned();
        *changed.last_mut().unwrap() ^= 1;
        assert!(verify(&changed, None).is_err());
        assert!(verify(FIXTURE, Some("bhjbjhdgbimjbehinljifoimfjlahmpp")).is_err());
        assert!(verify(FIXTURE, Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")).is_err());
    }
    #[test]
    fn archive_paths_and_store_addresses() {
        for p in [
            "../manifest.json",
            "x/../asset",
            "C:/foo",
            "/abs",
            "dir\\asset",
            "nul.txt",
            "asset.",
            "thing:ads",
            "CONIN$",
            "COM¹.txt",
        ] {
            assert!(relative_path(p).is_err());
        }
        assert!(relative_path("assets/thing.js").is_ok());
        let id = "bhjbjhdgbimjbehinljifoimfjlahmpp";
        assert_eq!(
            store_id(&format!(
                "https://chromewebstore.google.com/detail/sample/{id}?hl=en"
            )),
            Some(id)
        );
        assert_eq!(store_id(id), Some(id));
        assert!(store_id(&format!("https://example.org/detail/{id}")).is_none());
    }
    #[test]
    fn package_preparation_is_exclusive_and_preserves_installed_files() {
        let root = std::env::temp_dir().join(format!("Aeris-CRX-prepare-{}", std::process::id()));
        let mut first = verify(FIXTURE, None).unwrap().extract(&root).unwrap();
        assert!(verify(FIXTURE, None).unwrap().extract(&root).is_err());
        first.publish().unwrap();
        let installed = first.folder.clone();
        first.installed();
        drop(first);
        let second = verify(FIXTURE, None).unwrap().extract(&root).unwrap();
        assert_ne!(second.folder, installed);
        assert!(installed.join("manifest.json").is_file());
        drop(second);
        fs::remove_dir_all(installed).unwrap();
        fs::remove_dir(root).unwrap();
    }
    #[test]
    #[ignore = "Downloads an extension from the Chrome Web Store"]
    fn production_store_signed_package() {
        let id = "ddkjiahejlhfcafbddmgiahcphecmpfh";
        let bytes = crate::package_install::download(id, "156.0.0.0").unwrap();
        let verified = verify(&bytes, Some(id)).unwrap();
        let root = std::env::temp_dir().join(format!("Aeris-Store-Proof-{}", std::process::id()));
        let package = verified.extract(&root).unwrap();
        assert_eq!(package.id, id);
        assert_eq!(package.manifest["manifest_version"], 3);
        drop(package);
        fs::remove_dir(root).unwrap();
    }
}
