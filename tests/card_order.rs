#[path = "../core/src/cards/order.rs"]
mod order;
use order::*;
fn k(name: &'static [u8]) -> Key {
    Key::new(name, None).unwrap()
}
fn home(o: &Order) -> Vec<Key> {
    o.home().map(|(_, e)| e.key).collect()
}
fn more(o: &Order) -> Vec<Key> {
    o.entries()
        .iter()
        .filter(|e| e.key.readout.is_none() && !e.hidden)
        .map(|e| e.key)
        .collect()
}
#[test]
fn more_hidden_and_home_orders_survive_reenumeration() {
    let mut o = Order::EMPTY;
    let [a, b, c] = [k(b"brightness\0"), k(b"test_a-3\0"), k(b"clock\0")];
    let cpu = Key::new(b"monitor\0", Some(7)).unwrap();
    let ram = Key::new(b"monitor\0", Some(0)).unwrap();
    for item in [a, b, c, cpu, ram] {
        o.ensure(item).unwrap();
    }
    assert!(o.apply(2, Edit::Pin(true)));
    assert!(!o.apply(2, Edit::Pin(true)));
    assert!(o.apply(0, Edit::Pin(true)));
    assert_eq!(more(&o), [b]);
    assert!(!o.apply(2, Edit::Move { to: 3, home: true }));
    assert_eq!(home(&o), [cpu, ram, c, a]);
    assert!(o.apply(0, Edit::Hide(false)));
    assert!(o.apply(0, Edit::Move { to: 1, home: false }));
    assert_eq!(more(&o), [b, a]);
    assert!(o.apply(4, Edit::Move { to: 3, home: true }));
    assert_eq!(home(&o), [ram, cpu, c, a]);
    let mut bytes = [0; MAX_BYTES];
    let mut saved = Order::EMPTY;
    assert!(saved.decode(o.encode(&mut bytes)));
    for id in [ram, cpu, c, b, a, k(b"new\0")] {
        saved.ensure(id).unwrap();
    }
    assert_eq!(home(&saved), [ram, cpu, c, a]);
    assert!(saved.apply(saved.find(c).unwrap(), Edit::Hide(false)));
    assert_eq!(more(&saved), [b, a, c, k(b"new\0")]);
    assert!(saved.apply(saved.find(c).unwrap(), Edit::Pin(false)));
    assert_eq!(home(&saved), [ram, cpu, a]);
    assert!(!saved.apply(saved.find(cpu).unwrap(), Edit::Pin(false)));
    assert!(!saved.apply(saved.find(ram).unwrap(), Edit::Hide(true)));
    saved.prune(|key| key.module() != b"monitor\0");
    assert_eq!(home(&saved), [a]);
}
#[test]
fn corrupt_truncated_and_unknown_versions_are_rejected() {
    let mut o = Order::EMPTY;
    o.ensure(k(b"steps\0"));
    let mut bytes = [0; MAX_BYTES];
    let saved = o.encode(&mut bytes).to_vec();
    for i in 0..saved.len() {
        assert!(!o.decode(&saved[..i]));
        let mut b = saved.clone();
        b[i] ^= 1;
        assert!(!o.decode(&b));
    }
    assert!(!o.decode(&[0; MAX_BYTES]));
    assert!(Key::new(b"/bad\0", None).is_none());
    assert!(Key::new(b"bad\0extra\0", None).is_none());
}
#[test]
fn bounded_orders_and_bidirectional_moves() {
    let mut o = Order::EMPTY;
    for i in 0..CAPACITY {
        let id = format!("a{i}\0");
        o.ensure(Key::new(id.as_bytes(), None).unwrap()).unwrap();
        assert!(o.apply(i, Edit::Pin(true)));
        assert!(o.apply(i, Edit::Hide(false)));
    }
    assert!(o.ensure(k(b"overflow\0")).is_none());
    let mut c = Order::EMPTY;
    c.copy_from(&o);
    assert!(c.apply(
        0,
        Edit::Move {
            to: CAPACITY - 1,
            home: true
        }
    ));
    assert_eq!(home(&c).last(), Some(&k(b"a0\0")));
    assert!(c.apply(CAPACITY - 1, Edit::Move { to: 0, home: false }));
    assert_eq!(more(&c)[0], k(b"a127\0"));
    assert_ne!(more(&c), more(&o));
    let mut b = [0; MAX_BYTES];
    assert!(o.decode(c.encode(&mut b)));
    assert_eq!(home(&c), home(&o));
}

#[test]
fn pin_hidden_restore_and_explicit_hide_are_independent() {
    let mut o = Order::EMPTY;
    let a = k(b"test\0");
    o.ensure(a);
    assert!(o.apply(0, Edit::Pin(true)));
    assert!(more(&o).is_empty());
    let mut bytes = [0; MAX_BYTES];
    let mut saved = Order::EMPTY;
    assert!(saved.decode(o.encode(&mut bytes)));
    assert!(saved.apply(0, Edit::Pin(false)));
    assert_eq!(more(&saved), [a]);
    assert!(o.apply(0, Edit::Hide(false)));
    assert!(saved.decode(o.encode(&mut bytes)));
    assert_eq!(more(&saved), [a]);
    assert_eq!(home(&saved), [a]);
    assert!(saved.apply(0, Edit::Hide(true)));
    assert!(saved.apply(0, Edit::Pin(false)));
    assert!(more(&saved).is_empty());
    assert!(home(&saved).is_empty());
}
#[test]
fn migrate_old_pins_once_without_overriding_explicit_restore() {
    let mut o = Order::EMPTY;
    let a = k(b"clock\0");
    let b = k(b"brightness\0");
    for (i, item) in [a, b].iter().enumerate() {
        o.ensure(*item);
        assert!(o.apply(i, Edit::Pin(true)));
        assert!(o.apply(i, Edit::Hide(false)));
    }
    assert!(o.apply(1, Edit::Hide(true)));
    let mut bytes = [0; MAX_BYTES];
    let mut legacy = o.encode(&mut bytes).to_vec();
    legacy[..4].copy_from_slice(b"CCL1");
    assert!(o.decode(&legacy));
    assert!(more(&o).is_empty());
    assert_eq!(home(&o), [a, b]);
    assert!(o.apply(0, Edit::Pin(false)));
    assert!(o.apply(1, Edit::Pin(false)));
    assert_eq!(more(&o), [a]);
    assert!(o.apply(0, Edit::Pin(true)));
    assert!(o.apply(0, Edit::Hide(false)));
    let data = o.encode(&mut bytes);
    assert!(o.decode(data));
    assert_eq!(more(&o), [a]);
    assert_eq!(home(&o), [a]);
}
