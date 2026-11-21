use super::packets::{peer_relay_frame, predict_ports};
use super::*;
use boringtun::x25519::PublicKey;

#[test]
fn key_roundtrip() {
    let secret = StaticSecret::random_from_rng(rand::rngs::OsRng);
    let public = PublicKey::from(&secret);
    let s = encode_key(&public);
    assert_eq!(decode_key(&s).unwrap().as_bytes(), public.as_bytes());
    assert!(decode_key("not-base64!!").is_err());
    assert!(decode_key("aGVsbG8=").is_err());
}

#[test]
fn dst_address_v4() {
    let mut pkt = [0u8; 20];
    pkt[0] = 0x45;
    pkt[16..20].copy_from_slice(&[10, 99, 0, 7]);
    assert_eq!(
        Tunn::dst_address(&pkt),
        Some(IpAddr::V4(Ipv4Addr::new(10, 99, 0, 7)))
    );
}

#[test]
fn predict_ports_covers_increments_without_overflow() {
    let near_max: SocketAddr = "203.0.113.7:65534".parse().unwrap();
    let v6: SocketAddr = "[2001:db8::1]:1000".parse().unwrap();
    assert_eq!(
        predict_ports(&[near_max, v6], 3),
        vec!["203.0.113.7:65535".parse().unwrap()]
    );
    let base: SocketAddr = "203.0.113.7:4000".parse().unwrap();
    assert_eq!(
        predict_ports(&[base, base], 2),
        vec![
            "203.0.113.7:4001".parse().unwrap(),
            "203.0.113.7:4002".parse().unwrap()
        ]
    );
}

#[test]
fn peer_relay_frame_roundtrip() {
    let dest = [7u8; 32];
    let wg = b"wg-bytes";
    let frame = peer_relay_frame(&dest, wg);
    assert!(frame.starts_with(PEER_RELAY_MAGIC));
    assert_eq!(&frame[4..36], &dest);
    assert_eq!(&frame[PEER_RELAY_HEADER..], wg);
    assert_eq!(peer_key(&dest), encode_key(&PublicKey::from(dest)));
}

#[test]
fn dh_proof_matches_on_both_sides() {
    let a = StaticSecret::random_from_rng(rand::rngs::OsRng);
    let b = StaticSecret::random_from_rng(rand::rngs::OsRng);
    let pa = PublicKey::from(&a);
    let pb = PublicKey::from(&b);
    assert_eq!(dh_proof(&a, &pb, "nonce"), dh_proof(&b, &pa, "nonce"));
    assert_ne!(dh_proof(&a, &pb, "n1"), dh_proof(&a, &pb, "n2"));
}
