//! Changing the keys of a vault by hand. Without `--sign` it only shows what there is to sign. Nothing of it goes to the
//! server: people give each other the groups and the signatures, and anybody with an account on the vault's network
//! brings them to the vault with `--payer`.

use std::{path::Path, str::FromStr, time::Duration};

use toketoke_chains::{
    stellar::Network,
    vault::{self, Fate, Signature},
};
use toketoke_guardian::{
    identity::{Identity, read_private},
    keys::{self, Order, Step},
    relay,
};

use super::{Way, on_time, read_config, refused};

const USAGE: &str = "\
usage: toketoke-guardian keys <propose|accept|recover> --config <file> --gateway <C...> --groups <file>
         [--expiry <unix seconds>]                 show what there is to sign
         --identity <file> --sign                  and sign it
         --signature <hex>... --payer <file>       or bring signatures to the vault, paid by this key";

struct Arguments {
    step: Step,
    config: String,
    gateway: String,
    groups: String,
    expiry: Option<u64>,
    identity: Option<String>,
    sign: bool,
    signatures: Vec<Signature>,
    payer: Option<String>,
}

fn parse(mut args: impl Iterator<Item = String>) -> Option<Arguments> {
    let step = match args.next()?.as_str() {
        "propose" => Step::Propose,
        "accept" => Step::Accept,
        "recover" => Step::Recover,
        _ => return None,
    };
    let (mut config, mut gateway, mut groups, mut identity) = (None, None, None, None);
    let (mut expiry, mut payer, mut sign, mut signatures) = (None, None, false, Vec::new());
    while let Some(flag) = args.next() {
        if flag == "--sign" {
            sign = true;
            continue;
        }
        let value = args.next()?;
        match flag.as_str() {
            "--config" => config = Some(value),
            "--gateway" => gateway = Some(value),
            "--groups" => groups = Some(value),
            "--identity" => identity = Some(value),
            "--payer" => payer = Some(value),
            "--expiry" => expiry = Some(u64::from_str(&value).ok()?),
            "--signature" => signatures.push(hex::decode(value).ok()?.try_into().ok()?),
            _ => return None,
        }
    }
    // Signing and sending are two steps, mostly of two people.
    let whole = sign == identity.is_some()
        && payer.is_some() != signatures.is_empty()
        && !(sign && payer.is_some());
    whole.then_some(Arguments {
        step,
        config: config?,
        gateway: gateway?,
        groups: groups?,
        expiry,
        identity,
        sign,
        signatures,
        payer,
    })
}

pub async fn run(args: impl Iterator<Item = String>) -> Result<String, String> {
    let args = parse(args).ok_or(USAGE)?;
    let config = read_config(&args.config)?;
    let text = std::fs::read(&args.groups).map_err(|e| format!("{}: {e}", args.groups))?;
    let groups = keys::parse_groups(&text).map_err(|e| format!("{}: {e}", args.groups))?;

    let route = config
        .routes
        .into_iter()
        .find(|r| r.gateway == args.gateway);
    let route = route.ok_or_else(|| format!("{} is not in the settings", args.gateway))?;
    let (kind, start, url) = (route.kind, route.start, route.rpc[0].clone());
    let stellar = Network::new(&config.passphrase);
    let way = Way::open(route, &stellar, config.stellar_rpc.each_ref())?;
    let served = &way.served;
    let read = keys::read(&way.gates, way.vaults(), served).await;
    let (now_has, now) = read.and_then(on_time).map_err(refused)?;
    let order =
        Order::new(args.step, served, &now_has, groups, now, args.expiry).map_err(refused)?;
    // Before the key is even read.
    println!("{}", order.show(served, &now_has));

    if let Some(identity) = args.identity.filter(|_| args.sign) {
        let key = Identity::load_message_key(Path::new(&identity))?;
        let (guardian, signature) = order.sign(&key).map_err(refused)?;
        return Ok(format!(
            "signed by {}\n\nAll others need --expiry {} too. To bring it to the vault:\n--signature {}",
            hex::encode(guardian),
            order.expiry,
            hex::encode(signature)
        ));
    }
    let Some(payer) = args.payer else {
        return Ok(format!(
            "Nothing was signed. Compare all of it, then add --identity <file> --sign --expiry {}",
            order.expiry
        ));
    };
    let call = order.call(args.signatures)?;
    let key = read_private(Path::new(&payer))?;
    let key = std::str::from_utf8(&key)
        .ok()
        .and_then(|k| relay::word(k.trim()));
    let key = key.ok_or_else(|| format!("{payer}: not a key of 32 bytes in hex"))?;
    let courier = vault::open(kind, &url, served.route.clone(), start, Some(key));
    let courier = courier.map_err(|e| e.to_string())?;
    let sent = courier.prepare(&call).await.map_err(|e| e.to_string())?;
    println!("transaction {}", sent.tx);
    loop {
        match courier.send(&sent).await.map_err(|e| e.to_string())? {
            Fate::Applied => return Ok("done".into()),
            Fate::Open => tokio::time::sleep(Duration::from_secs(3)).await,
            Fate::Failed | Fate::Dead => return Err("the transaction did nothing".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    const FILES: &str = "propose --config c --gateway g --groups f";

    fn taken(line: &str) -> bool {
        parse(line.split_whitespace().map(String::from)).is_some()
    }

    #[test]
    fn nothing_is_signed_or_sent_by_half_a_command() {
        let signature = format!("--signature {}", "11".repeat(65));
        for (rest, good) in [
            (String::new(), true),
            ("--expiry 1800000000".into(), true),
            ("--identity i --sign".into(), true),
            (format!("{signature} {signature} --payer p"), true),
            ("--identity i".into(), false),
            ("--sign".into(), false),
            ("--payer p".into(), false),
            (signature.clone(), false),
            (format!("--identity i --sign {signature} --payer p"), false),
            ("--signature 11 --payer p".into(), false),
            ("--expiry soon".into(), false),
            ("--expiry".into(), false),
            ("--force yes".into(), false),
        ] {
            assert_eq!(taken(&format!("{FILES} {rest}")), good, "{rest}");
        }
        assert!(!taken("propose --config c --gateway g"));
        assert!(!taken("release --config c --gateway g --groups f"));
        assert!(!taken(""));
    }
}
