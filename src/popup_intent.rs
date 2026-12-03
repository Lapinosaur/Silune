use crate::*;
use ring::rand::{SecureRandom, SystemRandom};
use siphasher::sip::SipHasher24;
use std::{
    collections::HashSet,
    hash::Hasher,
    time::{SystemTime, UNIX_EPOCH},
};

const ACTIONS: &[&str] = &[
    "link",
    "dialog",
    "aeris-link-front",
    "aeris-link-behind",
    "aeris-link-peek",
    "aeris-link-split",
    "aeris-pinned-link",
    "aeris-pinned-peek",
    "sidebar",
    "bookmark",
];

pub(crate) struct Intent {
    keys: [u64; 2],
    spent: RefCell<HashSet<(u64, u64)>>,
}
impl Intent {
    pub(crate) unsafe fn attach(web: &ICoreWebView2) -> Result<Self> {
        let mut bytes = [0u8; 16];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| Error::from(E_FAIL))?;
        let keys = [
            u64::from_le_bytes(bytes[..8].try_into().unwrap()),
            u64::from_le_bytes(bytes[8..].try_into().unwrap()),
        ];
        let script = include_str!("../target/web/popup-intent.js")
            .replace("SILUNE_INTENT_FIRST", &format!("0x{:016x}", keys[0]))
            .replace("SILUNE_INTENT_SECOND", &format!("0x{:016x}", keys[1]));
        web.AddScriptToExecuteOnDocumentCreated(
            PCWSTR(wide(&script).as_ptr()),
            &webview2_com::AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                |status, _| status,
            )),
        )?;
        Ok(Self {
            keys,
            spent: Default::default(),
        })
    }
    // The destination may observe its window.name. Only the first use within ten seconds is valid.
    pub(crate) fn consume(&self, name: &str) -> Option<&'static str> {
        let [kind, time, nonce, mac]: [&str; 4] = name
            .strip_prefix("silune-action.")?
            .split('.')
            .collect::<Vec<_>>()
            .try_into()
            .ok()?;
        let index = kind.parse::<usize>().ok()?;
        let action = *ACTIONS.get(index)?;
        let timestamp = time.parse::<u64>().ok()?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        if timestamp > now + 1 || now.saturating_sub(timestamp) > 10 {
            return None;
        }
        let random = u64::from_str_radix(nonce, 16).ok()?;
        let tag = u64::from_str_radix(mac, 16).ok()?;
        let mut hash = SipHasher24::new_with_keys(self.keys[0], self.keys[1]);
        hash.write(&random.to_le_bytes());
        hash.write(&((timestamp << 8) | index as u64).to_le_bytes());
        if hash.finish() != tag {
            return None;
        }
        let mut spent = self.spent.borrow_mut();
        spent.retain(|(t, _)| now.saturating_sub(*t) <= 10);
        spent.insert((timestamp, random)).then_some(action)
    }
}
