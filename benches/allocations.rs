//! Counts the heap allocations the bank makes as a host runs deposits, and the share of them
//! that are erased values (`Val`): `cargo bench --bench allocations [deposits]`.

use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::story;
use bank_domain::{CurrentActor, DepositMoney, OpenAccount, Score, Scored, bank};
use serde_json::Value;
use std::error::Error;
use std::io::{self, Write};
use std::path::Path;

#[global_allocator]
static ALLOCATOR: dhat::Alloc = dhat::Alloc;

const VAL_MODULE: &str = "::dynamic::val::";

#[derive(Clone, Copy, Default)]
struct Allocated {
    blocks: u64,
    bytes: u64,
}

impl Allocated {
    fn add(&mut self, other: Allocated) {
        self.blocks += other.blocks;
        self.bytes += other.bytes;
    }
}

struct OneDecimal(u64);

impl OneDecimal {
    fn of(divisor: u64) -> OneDecimal {
        OneDecimal(divisor.max(1))
    }

    fn ratio(&self, count: u64) -> String {
        let tenths = (count * 10 + self.0 / 2) / self.0;
        format!("{}.{}", tenths / 10, tenths % 10)
    }
}

#[story]
fn bank_host() -> Result<Host, Box<dyn Error>> {
    let host = Host::builder(bank().map_err(|err| err.to_string())?)
        .adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.0 }) })
        .provide(CurrentActor::Customer("sam"))
        .build()
        .map_err(|err| err.to_string())?;
    host.send(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
        .map_err(|err| err.to_string())?;
    block_on(host.settle()).map_err(|err| err.to_string())?;
    Ok(host)
}

#[story]
fn deposit(host: &Host, deposits: u64) -> Result<(), Box<dyn Error>> {
    for _ in 0..deposits {
        host.send(DepositMoney { account_id: "a-1", amount: 100 })
            .map_err(|err| err.to_string())?;
        block_on(host.settle()).map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn all_and_erased(path: &Path) -> Result<(Allocated, Allocated), Box<dyn Error>> {
    let profile: Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    let frames = profile["ftbl"].as_array().ok_or("the profile lists no frames")?;
    let erasing: Vec<bool> =
        frames.iter().map(|frame| frame.as_str().is_some_and(|f| f.contains(VAL_MODULE))).collect();
    let sites = profile["pps"].as_array().ok_or("the profile lists no call sites")?;
    let (mut all, mut erased) = (Allocated::default(), Allocated::default());
    for site in sites {
        let here = Allocated {
            blocks: site["tbk"].as_u64().ok_or("a call site without its blocks")?,
            bytes: site["tb"].as_u64().ok_or("a call site without its bytes")?,
        };
        all.add(here);
        let stack = site["fs"].as_array().ok_or("a call site without its frames")?;
        let made_erased = stack
            .iter()
            .filter_map(Value::as_u64)
            .filter_map(|frame| usize::try_from(frame).ok())
            .any(|frame| erasing.get(frame).copied().unwrap_or(false));
        if made_erased {
            erased.add(here);
        }
    }
    Ok((all, erased))
}

fn main() -> Result<(), Box<dyn Error>> {
    let deposits: u64 = match std::env::args().nth(1).as_deref() {
        None | Some("--bench") => 1_000,
        Some(count) => count.parse()?,
    };
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("allocations-dhat.json");
    let host = bank_host()?;
    let profiler = dhat::Profiler::builder().file_name(&path).build();
    deposit(&host, deposits)?;
    drop(profiler);
    let (all, erased) = all_and_erased(&path)?;
    if erased.blocks == 0 {
        return Err(
            "no call site names an erased value: the bench profile lost its debug info".into()
        );
    }
    let mut out = io::stdout().lock();
    let per = OneDecimal::of(deposits);
    writeln!(out, "bank: {deposits} deposits, each sent and settled")?;
    for (what, part) in [("all allocations:", all), ("erased values:  ", erased)] {
        writeln!(
            out,
            "{what} {:9} blocks ({:>7}/deposit) {:11} bytes ({:>8}/deposit)",
            part.blocks,
            per.ratio(part.blocks),
            part.bytes,
            per.ratio(part.bytes)
        )?;
    }
    writeln!(
        out,
        "share erased:    {}% of blocks, {}% of bytes",
        OneDecimal::of(all.blocks).ratio(erased.blocks * 100),
        OneDecimal::of(all.bytes).ratio(erased.bytes * 100)
    )?;
    writeln!(out, "profile: {}", path.display())?;
    Ok(())
}
