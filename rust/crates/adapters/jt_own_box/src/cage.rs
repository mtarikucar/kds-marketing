//! What the process that runs a business's code can still do once it has closed itself in: answer
//! on the two pipes it was given, and compute. It opens no file, reaches no network, starts no
//! program and sees no other process; the records come and go through the pipes.
//!
//! QuickJS and SQLite already keep the code from all of that. This is for the day one of them has
//! a hole: whoever gets through it stands in here, with one workspace's records and nothing else.

#[cfg(target_os = "linux")]
pub fn close() -> Result<(), String> {
    use std::collections::BTreeMap;

    use rustix::process::{Resource, Rlimit, Signal, set_parent_process_death_signal, setrlimit};
    use seccompiler::{
        BpfProgram, SeccompAction, SeccompCmpArgLen::Dword, SeccompCmpOp, SeccompCondition,
        SeccompFilter, SeccompRule,
    };

    let at = |what: &str, e: &dyn std::fmt::Display| format!("{what}: {e}");
    let most = |r: Resource, n: u64| {
        let limit = Rlimit {
            current: Some(n),
            maximum: Some(n),
        };
        setrlimit(r, limit).map_err(|e| at("limit", &e))
    };
    // No one is left to answer once the server is gone.
    set_parent_process_death_signal(Some(Signal::KILL)).map_err(|e| at("signal", &e))?;
    most(Resource::Core, 0)?;
    most(Resource::Fsize, 0)?;
    most(Resource::Data, 256 << 20)?;
    most(Resource::Cpu, crate::job::JOB.as_secs() + 5)?;

    let is = |arg: u8, op: SeccompCmpOp, value: u64| {
        SeccompCondition::new(arg, Dword, op, value).map_err(|e| at("filter", &e))
    };
    let when = |c: SeccompCondition| SeccompRule::new(vec![c]).map_err(|e| at("filter", &e));
    let fd = |n: u64| when(is(0, SeccompCmpOp::Eq, n)?);
    // Memory that can be written is never run.
    let plain = || when(is(2, SeccompCmpOp::MaskedEq(EXEC), 0)?);

    let mut rules: BTreeMap<i64, Vec<SeccompRule>> =
        CALLS.iter().map(|call| (*call, vec![])).collect();
    rules.insert(nr::READ, vec![fd(0)?]);
    rules.insert(nr::WRITE, vec![fd(1)?, fd(2)?]);
    rules.insert(nr::MMAP, vec![plain()?]);
    rules.insert(nr::MPROTECT, vec![plain()?]);
    let filter = SeccompFilter::new(
        rules,
        SeccompAction::Errno(1),
        SeccompAction::Allow,
        std::env::consts::ARCH
            .try_into()
            .map_err(|e| at("filter", &e))?,
    )
    .map_err(|e| at("filter", &e))?;
    let program: BpfProgram = filter.try_into().map_err(|e| at("filter", &e))?;
    seccompiler::apply_filter_all_threads(&program).map_err(|e| at("filter", &e))?;

    // Seen, not believed.
    if std::fs::File::open("/proc/self/exe").is_ok() || std::fs::read_dir("/").is_ok() {
        return Err("the box still opens files".into());
    }
    if std::net::UdpSocket::bind(("127.0.0.1", 0)).is_ok() {
        return Err("the box still opens sockets".into());
    }
    if std::process::Command::new("/bin/true").spawn().is_ok() {
        return Err("the box still starts programs".into());
    }
    Ok(())
}

/// `PROT_EXEC`.
#[cfg(target_os = "linux")]
const EXEC: u64 = 4;

/// The system calls a program needs only to compute, by their numbers in Linux's own tables.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod nr {
    pub const READ: i64 = 0;
    pub const WRITE: i64 = 1;
    pub const MMAP: i64 = 9;
    pub const MPROTECT: i64 = 10;
    pub const CALLS: &[i64] = &[
        3,   // close
        5,   // fstat
        11,  // munmap
        12,  // brk
        13,  // rt_sigaction
        14,  // rt_sigprocmask
        15,  // rt_sigreturn
        24,  // sched_yield
        25,  // mremap
        28,  // madvise
        35,  // nanosleep
        39,  // getpid
        60,  // exit
        96,  // gettimeofday
        131, // sigaltstack
        186, // gettid
        202, // futex
        219, // restart_syscall
        228, // clock_gettime
        230, // clock_nanosleep
        231, // exit_group
        318, // getrandom
    ];
}
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
mod nr {
    pub const READ: i64 = 63;
    pub const WRITE: i64 = 64;
    pub const MMAP: i64 = 222;
    pub const MPROTECT: i64 = 226;
    pub const CALLS: &[i64] = &[
        57,  // close
        80,  // fstat
        93,  // exit
        94,  // exit_group
        98,  // futex
        101, // nanosleep
        113, // clock_gettime
        115, // clock_nanosleep
        124, // sched_yield
        128, // restart_syscall
        132, // sigaltstack
        134, // rt_sigaction
        135, // rt_sigprocmask
        139, // rt_sigreturn
        169, // gettimeofday
        172, // getpid
        178, // gettid
        214, // brk
        215, // munmap
        216, // mremap
        233, // madvise
        278, // getrandom
    ];
}
#[cfg(target_os = "linux")]
use nr::CALLS;

/// WebAssembly is closed by what it is given: whoever starts it hands it two pipes and a clock.
#[cfg(target_os = "wasi")]
pub fn close() -> Result<(), String> {
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "wasi")))]
pub fn close() -> Result<(), String> {
    Err("a business's own code runs on Linux only".into())
}
