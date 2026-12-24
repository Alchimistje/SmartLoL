//! Manual check: print the tips context and Haiku's tips for one champion/role
//! from the installed client's local bundle. `cargo run --example tips_probe -- 103 MIDDLE`
use std::path::PathBuf;

use smartlol_client_lib::{bundle::{Bundle, Profile, Role}, tips};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let champ: i32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(103);
    let role = Role::parse(args.get(2).map(String::as_str).unwrap_or("MIDDLE")).unwrap();
    let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let bundle_path = std::fs::read_dir(local.join("bundles")).unwrap().flatten().map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "sqlite")).unwrap();
    let b = Bundle::open(&bundle_path).unwrap();
    let p = Profile::open(&local.join("profiles").join("profile.sqlite")).ok();
    let (names, _) = smartlol_client_lib::ddragon::load(&local.join("ddragon"), &b.ddragon_version).await;
    let mut ctx = tips::queue_context(&b, &names, p.as_ref(), champ, role);
    tips::attach_kits(&mut ctx, &local.join("ddragon")).await;
    println!("{}", serde_json::to_string_pretty(&ctx).unwrap());
    let cfg = PathBuf::from(std::env::var("APPDATA").unwrap()).join("nl.smartlol.client");
    let key = smartlol_client_lib::summary::api_key(&cfg).expect("api key");
    match tips::generate(&key, &ctx).await {
        Ok(t) => t.iter().for_each(|t| println!("[{}] {}", t.topic, t.text)),
        Err(e) => println!("ERROR {e}"),
    }
}
