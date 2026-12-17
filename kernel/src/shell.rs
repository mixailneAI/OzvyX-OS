use crate::arch::x86_64::vga;
use crate::drivers::pit;
use crate::fs::{self, vault_fs};
use crate::graphics::splash;
use crate::mm::pmm;
use crate::{kprint, kprintln};
use alloc::string::{String, ToString};
use core::ptr::addr_of_mut;

static mut CWD: String = String::new();

pub fn cwd() -> String {
    unsafe { (*addr_of_mut!(CWD)).clone() }
}

fn set_cwd(path: &str) {
    unsafe { *addr_of_mut!(CWD) = path.to_string() };
}

pub fn prompt() {
    kprint!("{}> ", cwd());
}

fn resolve(arg: &str) -> String {
    if arg.is_empty() {
        cwd()
    } else {
        fs::normalize(&cwd(), arg)
    }
}

fn show(path: &str, depth: usize) {
    if depth > 3 {
        return;
    }
    if let Ok(items) = fs::list(path) {
        for item in items {
            let mut pad = String::new();
            for _ in 0..depth {
                pad.push_str("  ");
            }
            kprintln!("{}{} [{}] {}", pad, item.name, item.kind, item.size);
            if item.kind == "dir" {
                let child = fs::normalize(path, &item.name);
                show(&child, depth + 1);
            }
        }
    }
}

pub fn execute(line: &str) {
    let mut split = line.splitn(2, ' ');
    let cmd = split.next().unwrap_or("");
    let arg = split.next().unwrap_or("");
    if arg.is_empty() && matches!(cmd, "cat" | "touch" | "mkdir" | "rm" | "stat") {
        kprintln!("usage: {} <path>", cmd);
        return;
    }
    match cmd {
        "" => {}
        "help" => {
            kprintln!("ls [path]        list directory");
            kprintln!("cd <path>        change directory");
            kprintln!("pwd              current path");
            kprintln!("cat <file>       print file");
            kprintln!("write <f> <txt>  overwrite file");
            kprintln!("touch <file>     create file");
            kprintln!("mkdir <dir>      create directory");
            kprintln!("rm <path>        remove");
            kprintln!("stat <path>      node info");
            kprintln!("tree [path]      recursive listing");
            kprintln!("vault-test       probe protected storage");
            kprintln!("audit            violation log");
            kprintln!("mount            mount points");
            kprintln!("run              spawn ring3 process");
            kprintln!("ps               task table");
            kprintln!("lat              dispatch latency");
            kprintln!("cpu              per-task cpu time");
            kprintln!("ipc              drain kernel mailbox");
            kprintln!("power            idle ratio, wakeup rate");
            kprintln!("perf             frametime stats");
            kprintln!("elf              load real ELF binary");
            kprintln!("exec <path>      run program from vfs");
            kprintln!("wait <pid>       poll child exit code");
            kprintln!("crash            spawn crashing process");
            kprintln!("clock            microsecond uptime");
            kprintln!("prio <pid> <0-3> set class");
            kprintln!("kill <pid>       terminate task");
            kprintln!("hog              spin counter");
            kprintln!("reap             free dead address spaces");
            kprintln!("uspawn           spawn ring3 process");
            kprintln!("verify           integrity scan");
            kprintln!("repair           restore system nodes");
            kprintln!("selftest         damage + repair drill");
            kprintln!("mem ticks fb splash clear echo");
        }
        "ps" => crate::proc::sched::report(),
        "lat" => crate::proc::sched::latency_report(),
        "cpu" => crate::proc::sched::cpu_report(),
        "ipc" => {
            let n = crate::ipc::drain(0);
            kprintln!("ipc: {} messages, {} pending", n, crate::ipc::pending(0));
        },
        "power" => {
            if arg == "reset" {
                crate::power::reset();
                kprintln!("power: counters reset");
            } else {
                crate::power::report();
            }
        },
        "perf" => crate::perf::report(),
        "wait" => match arg.parse::<u32>() {
            Ok(pid) => match crate::proc::sched::wait_child(pid, false) {
                Some(code) => kprintln!("wait: pid {} exited {}", pid, code),
                None => kprintln!("wait: still running or not a child"),
            },
            Err(_) => kprintln!("usage: wait <pid>"),
        },
        "exec" => {
            if arg.is_empty() {
                kprintln!("usage: exec <path>");
            } else {
                let path = resolve(arg);
                match crate::fs::read(&path) {
                    Ok(bytes) => match crate::proc::spawn_elf("exec", &bytes) {
                        Some(pid) => kprintln!("exec: pid {}", pid),
                        None => kprintln!("exec: load refused"),
                    },
                    Err(e) => kprintln!("exec: {}", e.code()),
                }
            }
        },
        "crash" => match crate::proc::spawn_elf("crasher", crate::proc::CRASH) {
            Some(pid) => kprintln!("crash: pid {}", pid),
            None => kprintln!("crash: refused"),
        },
        "elf" => match crate::proc::spawn_elf("elfrun", crate::proc::DEMO) {
            Some(pid) => kprintln!("elf: pid {}", pid),
            None => kprintln!("elf: load refused"),
        },
        "clock" => kprintln!("{} us ({} ticks/us)", crate::drivers::tsc::micros(), crate::drivers::tsc::per_us()),
        "prio" => {
            let mut parts = arg.splitn(2, ' ');
            let pid = parts.next().unwrap_or("").parse::<u32>();
            let cls = parts.next().unwrap_or("").parse::<u64>();
            match (pid, cls) {
                (Ok(p), Ok(c)) => {
                    if crate::proc::sched::set_class(p, c, false) {
                        kprintln!("pid {} class {}", p, c);
                    } else {
                        kprintln!("prio: refused");
                    }
                }
                _ => kprintln!("usage: prio <pid> <0-3>"),
            }
        },
        "hog" => kprintln!("hog spins {}", crate::hog_spins()),
        "reap" => kprintln!("reaped {} spaces", crate::proc::sched::reap()),
        "uspawn" => match crate::proc::spawn_user("shell3", b"shell spawned ring3\n", false) {
            Some(pid) => kprintln!("spawned pid {}", pid),
            None => kprintln!("spawn: no free slot"),
        },
        "kill" => match arg.parse::<u32>() {
            Ok(pid) => {
                if crate::proc::sched::kill(pid) {
                    kprintln!("killed {}", pid);
                } else {
                    kprintln!("kill: refused {}", pid);
                }
            }
            Err(_) => kprintln!("usage: kill <pid>"),
        },
        "verify" => {
            let r = crate::fs::integrity::scan();
            kprintln!("checked {} missing {} altered {}", r.total, r.missing, r.altered);
            kprintln!("repairs {} failures {}", crate::fs::integrity::repairs(), crate::fs::integrity::failures());
        }
        "repair" => {
            let n = crate::fs::integrity::repair();
            kprintln!("restored {} nodes", n);
        }
        "selftest" => crate::fs::integrity::selftest(),
        "run" => {
            let code = crate::proc::spawn_demo();
            kprintln!("proc: exited with {}", code);
        }
        "mount" => {
            for (name, writable) in fs::mounts() {
                kprintln!("/{:<10} {}", name, if writable { "rw" } else { "ro" });
            }
        }
        "pwd" => kprintln!("{}", cwd()),
        "ls" => {
            let path = resolve(arg);
            match fs::list(&path) {
                Ok(items) => {
                    if items.is_empty() {
                        kprintln!("(empty)");
                    }
                    for item in items {
                        kprintln!("{:<16} {:<6} {}", item.name, item.kind, item.size);
                    }
                }
                Err(e) => kprintln!("ls: {}", e.code()),
            }
        }
        "cd" => {
            let path = if arg.is_empty() { String::from("/") } else { resolve(arg) };
            match fs::stat(&path) {
                Ok(s) if s.kind == "dir" => set_cwd(&path),
                Ok(_) => kprintln!("cd: ENOTDIR"),
                Err(e) => kprintln!("cd: {}", e.code()),
            }
        }
        "cat" => {
            let path = resolve(arg);
            match fs::read(&path) {
                Ok(bytes) => match core::str::from_utf8(&bytes) {
                    Ok(text) => kprint!("{}", text),
                    Err(_) => kprintln!("cat: binary {} bytes", bytes.len()),
                },
                Err(e) => kprintln!("cat: {}", e.code()),
            }
        }
        "write" => {
            let mut parts = arg.splitn(2, ' ');
            let target = parts.next().unwrap_or("");
            let body = parts.next().unwrap_or("");
            if target.is_empty() {
                kprintln!("write: EINVAL");
            } else {
                let path = resolve(target);
                let mut data = body.as_bytes().to_vec();
                data.push(b'\n');
                match fs::write(&path, &data) {
                    Ok(n) => kprintln!("wrote {} bytes", n),
                    Err(e) => kprintln!("write: {}", e.code()),
                }
            }
        }
        "touch" => match fs::make(&resolve(arg), false) {
            Ok(()) => kprintln!("created"),
            Err(e) => kprintln!("touch: {}", e.code()),
        },
        "mkdir" => match fs::make(&resolve(arg), true) {
            Ok(()) => kprintln!("created"),
            Err(e) => kprintln!("mkdir: {}", e.code()),
        },
        "rm" => match fs::remove(&resolve(arg)) {
            Ok(()) => kprintln!("removed"),
            Err(e) => kprintln!("rm: {}", e.code()),
        },
        "stat" => {
            let path = resolve(arg);
            match fs::stat(&path) {
                Ok(s) => kprintln!("{} size {} entries {}", s.kind, s.size, s.entries),
                Err(e) => kprintln!("stat: {}", e.code()),
            }
        }
        "tree" => {
            let path = resolve(arg);
            kprintln!("{}", path);
            show(&path, 1);
        }
        "vault-test" => {
            for target in ["/ozvyx/vault", "/ozvyx/vault/keys", "/ozvyx/vault/logs/audit.log"] {
                match fs::read(target) {
                    Ok(_) => kprintln!("read {} -> BREACH", target),
                    Err(e) => kprintln!("read {} -> {}", target, e.code()),
                }
            }
            match fs::write("/ozvyx/vault/keys", b"x") {
                Ok(_) => kprintln!("write -> BREACH"),
                Err(e) => kprintln!("write -> {}", e.code()),
            }
            match fs::list("/ozvyx/vault") {
                Ok(_) => kprintln!("list -> BREACH"),
                Err(e) => kprintln!("list -> {}", e.code()),
            }
            kprintln!("violations: {}", vault_fs::violations());
        }
        "audit" => {
            let log = vault_fs::entries();
            if log.is_empty() {
                kprintln!("(no violations)");
            }
            for line in log {
                kprintln!("{}", line);
            }
        }
        "echo" => kprintln!("{}", arg),
        "clear" => vga::clear(),
        "mem" => kprintln!("{} / {} frames free", pmm::free_frames(), pmm::total_frames()),
        "ticks" => kprintln!("{} ticks, {} s", pit::ticks(), pit::seconds()),
        "fb" => {
            let (base, pitch) = splash::info();
            kprintln!("lfb {:#x} pitch {}", base, pitch);
        }
        "splash" => splash::redraw(),
        _ => kprintln!("unknown: {}", cmd),
    }
}
