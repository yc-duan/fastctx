//! Holds a usage ledger's days' index against its day files, on a copy of
//! the ledger: `usage_days_drill --ledger LEDGER --scratch EMPTY_DIRECTORY`.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 5 || args[1] != "--ledger" || args[3] != "--scratch" {
        return Err("usage: usage_days_drill --ledger LEDGER_DIRECTORY --scratch EMPTY_DIRECTORY".into());
    }
    print!("{}", fastctx_node::usage_days_drill(std::path::Path::new(&args[2]), std::path::Path::new(&args[4]))?);
    Ok(())
}
