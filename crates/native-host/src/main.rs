//! Chrome Native Messaging host binary (`com.dealsonar.host`).
//!
//! Relays length-prefixed JSON frames verbatim between Chrome `stdin`/`stdout`
//! and the DealSonar desktop local IPC server. Started with `--agent-cli` (by the
//! `dealsonar-radar` launcher the desktop writes), it is the agent command instead.

use std::process::ExitCode;

use dealsonar_native_host::{run_relay, RelayConfig};

mod agent_cli;

fn main() -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("dealsonar-native-host: failed to start runtime: {err}");
            return ExitCode::FAILURE;
        }
    };

    let mut args = std::env::args_os().skip(1);
    if args
        .next()
        .is_some_and(|mode| mode == dealsonar_protocol::agent::AGENT_CLI_FLAG)
    {
        let args = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
        return ExitCode::from(runtime.block_on(agent_cli::run(args)));
    }

    let config = match RelayConfig::from_env() {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("dealsonar-native-host: failed to resolve IPC endpoint: {err}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run_relay(tokio::io::stdin(), tokio::io::stdout(), config)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("dealsonar-native-host: relay terminated with error: {err}");
            ExitCode::FAILURE
        }
    }
}
