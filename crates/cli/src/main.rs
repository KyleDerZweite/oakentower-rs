use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next(), args.next()) {
        (Some("combat"), Some(seed), None) if seed.parse::<u64>().is_ok() => {
            let r = oakentower_rs::benchmark(seed.parse().unwrap());
            println!("hits={} damage={} dps={:.2}", r.hits, r.damage, r.dps);
        }
        (Some("shop"), Some(level), None) if level.parse::<i32>().is_ok() => {
            let [c, r, e, l] = oakentower_rs::shop_odds(level.parse().unwrap());
            println!("common={c}% rare={r}% epic={e}% legendary={l}%");
        }
        _ => {
            eprintln!("Usage: oakentower-rs combat <seed> | shop <level>");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
