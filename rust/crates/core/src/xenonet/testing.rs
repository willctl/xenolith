//! Networks made from fixed test seeds, as XenoNet hands them out: real chains, signed by keys that
//! are nobody's. For tests alone (the `testing` feature).
#![allow(clippy::unwrap_used, missing_docs)]

use super::{ALPN, Bound, Known, bind_hello, hex};
use serde_json::{Value, json};
use std::sync::Arc;
use xenolib_authz::{ACTOR_PREFIX, Action, ActorGrant, ActorSlug, Binding, MachineId, Schema, TokenRoot};
use xenolib_id::keys::HostKey;
use xenolib_id::presence::{FixedCheck, prove};
use xenolib_id::sign::{KeyHome, SeedSigner, Signer};
use xenolib_log::network::{HostRef, NetworkPolicy, Op, Roster, found};
use xenolib_log::person::{self, DeviceKind, NewDevice, PersonChain};

pub const T: i64 = 1_792_512_000_000;
/// Sorts before `HOME`, so its rows are the first a lookup by endpoint finds.
pub const FOREIGN: &str = "net_00000000000000000000000000000001";
pub const HOME: &str = "net_00000000000000000000000000000002";

/// The context key a machine's Xenolith says hello with.
pub fn context_key() -> String {
    seed(99).public().id()
}

pub fn seed(b: u8) -> SeedSigner {
    SeedSigner::from_seed(&[b; 32], KeyHome::File).unwrap()
}

/// A machine made from `b`: its transport key, its machine key and its own device key.
pub struct Machine {
    pub id: &'static str,
    pub transport: HostKey,
    pub machine: SeedSigner,
    pub device: SeedSigner,
}

pub fn machine(id: &'static str, b: u8) -> Machine {
    Machine { id, transport: HostKey::from_secrets(&[b; 32], [b + 1; 32]).unwrap(), machine: seed(b + 2), device: seed(b + 3) }
}

impl Machine {
    pub fn endpoint(&self) -> String {
        hex(&self.transport.public().sign)
    }

    /// Its row, naming `device` as the person's device on it.
    pub fn row(&self, device: Option<&SeedSigner>) -> HostRef {
        HostRef { id: self.id.into(), keys: *self.transport.public(), window: false, device: device.map(|d| d.public().id()), machine: self.machine.public() }
    }

    /// The grant its XenoNet gives its Xenolith, as a hello carries it, and its root.
    pub fn grant(&self) -> (String, Value) {
        let root = TokenRoot::new(MachineId::new(self.id).unwrap(), &self.machine, T - 1000, T + 86_400_000).unwrap();
        let g = ActorGrant { actor: ActorSlug::new("xenolith").unwrap(), network: None, rights: vec![Action::CtxRead], until: T + 86_400_000 };
        let t = root.mint_actor_with(&g, &Schema::XENONET, &Binding::new(Some(&context_key()), Some(ALPN)).unwrap()).unwrap();
        (t.encode(ACTOR_PREFIX).unwrap(), root.certificate().to_json())
    }

    pub fn bind(&self, known: &Known, carried: &[&str]) -> Result<Bound, String> {
        let (grant, root) = self.grant();
        bind_hello(known, &self.endpoint(), carried.iter().map(|n| n.to_string()).collect(), &context_key(), Some(&grant), Some(&root), T)
    }
}

pub fn person_of(root: u8, devices: &[&SeedSigner]) -> PersonChain {
    let root = seed(root);
    let mut c = PersonChain::new();
    c.offer(person::found(&root, T - 1000).unwrap()).unwrap();
    for d in devices {
        let mut add = c.next(person::Body { op: person::Op::AddDevice(NewDevice { key: d.public(), kind: DeviceKind::Weaker, label: "test".into() }), at: T - 900 });
        let b = prove(*d, Some(&FixedCheck(true)), person::PAIR, &add.digest(), "test", T - 900).unwrap();
        add.sign(&root.public().id(), &root, Some(b)).unwrap();
        c.offer(add).unwrap();
    }
    c
}

/// `network`, founded by `founder` for `owner`, before any other machine is in it.
pub fn founded(network: &str, founder: &Machine, device: &SeedSigner, owner: &PersonChain) -> Roster {
    let mut r = Roster::with_policy(NetworkPolicy::with(Arc::new(owner.clone())));
    r.offer(found(network, founder.row(Some(device)), &founder.machine, owner.id().map(String::from), owner.head(), None, T).unwrap()).unwrap();
    r
}

pub fn step(r: &mut Roster, op: Op, host: HostRef, by: &Machine, device: &SeedSigner, owner: &PersonChain) -> Result<(), String> {
    let mut e = r.draft(op, host, None, T + r.len() as i64);
    e.person_head = owner.head();
    let block = e.presence_for(&r.view()).map(|w| prove(device, Some(&FixedCheck(true)), w, &e.digest(), "test", e.at).unwrap());
    e.sign_with(by.id, &by.machine, block).unwrap();
    r.offer(e).map(|_| ()).map_err(|e| e.message)
}

/// What XenoNet sends of `networks` and `persons`.
pub fn sent(networks: &[&Roster], persons: &[&PersonChain]) -> Value {
    json!({
        "networks": networks.iter().map(|r| json!({ "id": r.view().network, "chain": r.to_json() })).collect::<Vec<_>>(),
        "persons": persons.iter().map(|c| json!({ "person": c.id(), "chain": c.to_json() })).collect::<Vec<_>>(),
        "roots": [],
    })
}

pub fn handed_out(networks: &[&Roster], persons: &[&PersonChain]) -> Known {
    let (k, why) = Known::verify(&sent(networks, persons));
    assert!(why.is_empty(), "{why:?}");
    k
}
