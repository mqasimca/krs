fn main() {
    println!("cargo::rerun-if-changed=linker.ld");
    if std::env::var("TARGET").as_deref() == Ok("x86_64-unknown-none") {
        if std::env::var_os("CARGO_FEATURE_U1_USERS").is_some() {
            build_users();
        }
        let root = env!("CARGO_MANIFEST_DIR");
        println!("cargo::rustc-link-arg-bin=krs-kernel=-T{root}/linker.ld");
        println!("cargo::rustc-link-arg-bin=krs-kernel=--no-pie");
    }
}

fn build_users() {
    use std::{env, process::Command};
    println!("cargo::rerun-if-changed=src/user");
    let out = env::var("OUT_DIR").unwrap();
    let variants: Vec<_> = [
        "GUARD",
        "KGUARD",
        "IST",
        "STACKS",
        "CLOCK",
        "RETURN",
        "KERNEL",
        "FOREIGN",
        "READONLY",
        "SPIN",
        "VECTOR",
        "PORT",
        "UNKNOWN",
        "DOWNGRADE",
    ]
    .into_iter()
    .filter(|name| env::var_os(format!("CARGO_FEATURE_U1_{name}")).is_some())
    .collect();
    assert!(variants.len() <= 1, "select one U1 stimulus");
    let ipc = env::var_os("CARGO_FEATURE_I1_ECHO").is_some();
    assert!(!ipc || variants.is_empty(), "select one launch profile");
    let schedules: Vec<_> = ["QUEUE", "WAIT", "RXTIME", "TIMEOUT", "DEATH"]
        .into_iter()
        .filter(|name| env::var_os(format!("CARGO_FEATURE_I1_{name}")).is_some())
        .collect();
    assert!(schedules.len() <= 1, "select one IPC fixture");
    let restart = env::var_os("CARGO_FEATURE_R1_RESTART").is_some();
    assert!(!restart || schedules.is_empty(), "select one IPC fixture");
    for name in ["heartbeat", "probe", "echo", "supervisor"] {
        if name == "supervisor" && !restart {
            continue;
        }
        if name == "echo" && !ipc {
            continue;
        }
        let progress = env::var_os("CARGO_FEATURE_R1_PROGRESS").is_some();
        let source = if progress && name == "probe" {
            "progress_probe"
        } else if restart {
            match name {
                "heartbeat" => "restart_heartbeat",
                "probe" => "restart_probe",
                "echo" => "restart_echo",
                _ => "supervisor",
            }
        } else if !schedules.is_empty() && name != "heartbeat" {
            if name == "probe" {
                "race_client"
            } else {
                "race_echo"
            }
        } else if name == "probe" && ipc {
            "client"
        } else {
            name
        };
        let obj = format!("{out}/{name}.o");
        let mut assembler = Command::new("as");
        if progress {
            assembler.args(["--defsym", "PROGRESS=1"]);
        }
        if let Some(schedule) = schedules.first()
            && name != "heartbeat"
        {
            assembler.args(["--defsym", &format!("{schedule}=1")]);
        }
        if (name == "probe" && !ipc) || variants.contains(&"STACKS") {
            let variant = variants.first().copied().unwrap_or("KERNEL");
            assembler.args(["--defsym", &format!("{variant}=1")]);
        }
        assert!(
            assembler
                .args(["--64", "-o", &obj, &format!("src/user/{source}.S")])
                .status()
                .unwrap()
                .success()
        );
        assert!(
            Command::new("ld")
                .args([
                    "-nostdlib",
                    "-static",
                    "--build-id=none",
                    "-T",
                    "src/user/user.ld",
                    "-o",
                    &format!("{out}/{name}.elf"),
                    &obj
                ])
                .status()
                .unwrap()
                .success()
        );
    }
}
