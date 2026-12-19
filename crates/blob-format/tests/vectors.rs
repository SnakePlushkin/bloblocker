use base64::{Engine as _, engine::general_purpose::STANDARD as B64};
use blob_crypto::{self as c, Account, Entropy};
use blob_format as f;
use serde_json::json;
struct Seeded(u64);
impl Entropy for Seeded {
    fn fill(&mut self, out: &mut [u8]) -> c::Result<()> {
        for chunk in out.chunks_mut(32) {
            let hash =
                c::hash(&[b"blob test fixture only".as_slice(), &self.0.to_be_bytes()].concat());
            self.0 += 1;
            chunk.copy_from_slice(&hash[..chunk.len()]);
        }
        Ok(())
    }
}
#[test]
fn vectors() {
    let master = [42; 32];
    let a = Account::new(&master);
    let ns = a.ns_id("projects/demo");
    let nsk = [11; 32];
    let nk = c::derive(&nsk, &ns, b"names");
    let obj = c::id::<10>(&nk, b"obj\0", "hello.md");
    let wrap = c::derive(&nsk, &ns, b"dek-wrap");
    let mut rng = Seeded(0);
    let loc = f::Location {
        locker: [17; 16],
        ns,
        obj,
        version: 1,
    };
    let kr = f::keyring(&a, &loc.locker, &ns, &nsk, &mut rng).unwrap();
    assert_eq!(*f::read_keyring(&a, &loc.locker, &ns, &kr).unwrap(), nsk);
    let mut versions = vec![];
    let mut last = None;
    for size in [0, 1, 65536, 200000] {
        let pt = (0..size).map(|i| (i % 251) as u8).collect::<Vec<_>>();
        let meta = f::Meta {
            name: "hello.md".into(),
            content_type: "application/octet-stream".into(),
            plaintext_len: size as u64,
            sha256: c::hash(&pt),
            created_at: "2026-12-16T00:00:00Z".into(),
            written_by: "vector".into(),
            tags: vec!["example".into()],
            meta: Default::default(),
            approx_tokens: None,
            expires_at: None,
            deleted: false,
        };
        let file = f::version(loc, &wrap, &meta, &pt, &mut rng).unwrap();
        assert_eq!(
            f::VersionReader::new(loc, &wrap, &file)
                .unwrap()
                .all(&file)
                .unwrap(),
            pt
        );
        versions
            .push(json!({"size":size,"sha256":hex::encode(c::hash(&pt)),"file":B64.encode(file)}));
        last = Some(meta);
    }
    let entry = f::Entry {
        version: 1,
        file: format!(
            "ns/{}/o/{}/00000000000000000001-00000000",
            c::b32(&ns),
            c::b32(&obj)
        ),
        meta: last.unwrap(),
    };
    let head = f::Head {
        current: entry.clone(),
        versions: vec![entry],
    };
    let ids = [loc.locker.as_slice(), ns.as_slice(), obj.as_slice()].concat();
    let hk = c::derive(&nsk, &ns, b"head");
    let head_ct = f::record(2, &ids, &hk, &head, &mut rng).unwrap();
    let _: f::Head = f::read_record(2, &ids, &hk, &head_ct).unwrap();
    let mut index = f::Index::default();
    index.namespaces.insert(
        "projects/demo".into(),
        f::Namespace {
            ns_id: ns.to_vec(),
            created_at: "2026-12-16T00:00:00Z".into(),
            config: Default::default(),
            nsk_mac: None,
            catalogue: None,
        },
    );
    let idx = f::record(4, &loc.locker, &a.index, &index, &mut rng).unwrap();
    let _: f::Index = f::read_record(4, &loc.locker, &a.index, &idx).unwrap();
    for (kind, ids, key, b) in [
        (2, ids.as_slice(), &*hk, head_ct.as_slice()),
        (4, loc.locker.as_slice(), &*a.index, idx.as_slice()),
    ] {
        for i in 0..b.len() {
            let mut bad = b.to_vec();
            bad[i] ^= 1;
            assert!(f::read_record::<ciborium::value::Value>(kind, ids, key, &bad).is_err());
        }
    }
    let value = json!({"suite":1,"draft":"draft-connolly-cfrg-xwing-kem-06","master":hex::encode(master),"phrase":*c::phrase(&master).unwrap(),"pk":B64.encode(a.public_key()),"k_names":hex::encode(*a.names),"ns_id":hex::encode(ns),"obj_id":hex::encode(obj),"nsk":hex::encode(nsk),"keyring":B64.encode(kr),"head":B64.encode(head_ct),"index":B64.encode(idx),"versions":versions});
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/vectors/suite1.json");
    if std::env::var_os("BLOB_UPDATE_VECTORS").is_some() {
        std::fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
    }
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(value, saved);
}
