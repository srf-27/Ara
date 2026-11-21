use std::path::Path;

use anyhow::Result;

use crate::args::Cmd;

fn host_of(addr: &str) -> String {
    if let Ok(a) = addr.parse::<std::net::SocketAddr>() {
        return a.ip().to_string();
    }
    addr.rsplit_once(':')
        .map(|(h, _)| h.to_string())
        .unwrap_or_else(|| addr.to_string())
}

pub(crate) fn dispatch(command: Cmd, state_path: &Path) -> Result<()> {
    match command {
        Cmd::GenAccess { server, name } => {
            let mut state = ara_server::State::new();
            let access = state_path.with_file_name("access.json");
            state.load_tokens(&access);
            let token = state.gen_token();
            state.save_tokens(&access)?;
            let server_key =
                ara::engine::load_or_create_server_key(&state_path.with_file_name("server.key"));
            let server_pub = ara::engine::public_key_b64(&server_key);
            let (cert_pem, _) = ara_server::tls::ensure_cert(
                &state_path.with_file_name("server.crt"),
                &state_path.with_file_name("server.key.pem"),
                &host_of(&server),
            )?;
            let file = serde_json::json!({
                "server": server,
                "token": token,
                "name": name.unwrap_or_default(),
                "server_pub": server_pub,
                "cert_pem": cert_pem,
            });
            let path = state_path.with_file_name("access-file.json");
            std::fs::write(&path, serde_json::to_string_pretty(&file)?)?;
            println!("{}", serde_json::to_string_pretty(&file)?);
            eprintln!("wrote {}", path.display());
        }
        Cmd::Kick { room, id } => {
            if room.is_none() && id.is_none() {
                anyhow::bail!("give --room and/or --id");
            }
            let req = ara_server::KickRequest { room, id };
            let path = state_path.with_file_name("kick.json");
            std::fs::write(&path, serde_json::to_string(&req)?)?;
            eprintln!(
                "queued kick in {} (server applies within 5s)",
                path.display()
            );
        }
        Cmd::List => {
            let text = std::fs::read_to_string(state_path).unwrap_or_else(|_| "[]".into());
            let allocs: Vec<ara_server::Alloc> = serde_json::from_str(&text)?;
            let mut rooms: std::collections::BTreeMap<&str, Vec<&ara_server::Alloc>> =
                std::collections::BTreeMap::new();
            let now = std::time::SystemTime::now();
            for a in &allocs {
                if a.expires_at.is_none_or(|deadline| deadline > now) {
                    rooms.entry(a.network.as_str()).or_default().push(a);
                }
            }
            for (code, members) in rooms {
                println!(
                    "room {code}: {} saved virtual IP allocation(s)",
                    members.len()
                );
                for m in members {
                    println!("  {} -> {}", m.public_key, m.virtual_ip);
                }
            }
        }
    }
    Ok(())
}
