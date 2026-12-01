use super::{StatusResourceCounters, StatusResourceSnapshot};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::ProdexProcessInfo;
use crate::reports::{
    MAX_PROCESS_TABLE_ROWS, is_process_whitespace, parse_process_unsigned, process_fields,
};

const MAX_PROC_COUNTER: u64 = i64::MAX as u64;
const MAX_SOCKET_INODES: usize = 1_024;

struct ProcessCounterSample {
    cpu_ticks: u64,
    resident_bytes: u64,
    disk_read_bytes: u64,
    disk_write_bytes: u64,
}

impl StatusResourceCounters {
    fn add_process_sample(&mut self, sample: ProcessCounterSample) {
        self.process_cpu_ticks = self.process_cpu_ticks.saturating_add(sample.cpu_ticks);
        self.resident_bytes = self.resident_bytes.saturating_add(sample.resident_bytes);
        self.disk_read_bytes = self.disk_read_bytes.saturating_add(sample.disk_read_bytes);
        self.disk_write_bytes = self
            .disk_write_bytes
            .saturating_add(sample.disk_write_bytes);
    }

    fn add_network_sample(&mut self, rx_queue: u64, tx_queue: u64) {
        self.network_rx_queue_bytes = self.network_rx_queue_bytes.saturating_add(rx_queue);
        self.network_tx_queue_bytes = self.network_tx_queue_bytes.saturating_add(tx_queue);
    }
}

pub(super) fn collect_status_resource_counters(
    processes: &[ProdexProcessInfo],
) -> StatusResourceCounters {
    let mut pids = processes
        .iter()
        .map(|process| process.pid)
        .collect::<BTreeSet<_>>();
    pids.insert(std::process::id());
    let Some(system_cpu_ticks) = fs::read_to_string("/proc/stat")
        .ok()
        .and_then(|text| parse_system_cpu_ticks(&text))
    else {
        return StatusResourceCounters {
            process_count: pids.len(),
            runtime_process_count: processes.iter().filter(|process| process.runtime).count(),
            ..StatusResourceCounters::default()
        };
    };

    let mut counters = StatusResourceCounters {
        available: true,
        process_count: pids.len(),
        runtime_process_count: processes.iter().filter(|process| process.runtime).count(),
        system_cpu_ticks,
        memory_total_bytes: fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|text| parse_kib_field(&text, "MemTotal"))
            .unwrap_or_default(),
        ..StatusResourceCounters::default()
    };
    if pids.len() > MAX_PROCESS_TABLE_ROWS {
        counters.available = false;
        return counters;
    }
    let mut socket_inodes = HashSet::new();

    for pid in pids {
        let dir = PathBuf::from(format!("/proc/{pid}"));
        let process_cpu_ticks = fs::read_to_string(dir.join("stat"))
            .ok()
            .and_then(|text| parse_process_cpu_ticks(&text))
            .unwrap_or_default();
        let resident_bytes = fs::read_to_string(dir.join("status"))
            .ok()
            .and_then(|text| parse_kib_field(&text, "VmRSS"))
            .unwrap_or_default();
        let (disk_read_bytes, disk_write_bytes) = if let Ok(io) = fs::read_to_string(dir.join("io"))
        {
            (
                parse_u64_field(&io, "read_bytes").unwrap_or_default(),
                parse_u64_field(&io, "write_bytes").unwrap_or_default(),
            )
        } else {
            (0, 0)
        };
        counters.add_process_sample(ProcessCounterSample {
            cpu_ticks: process_cpu_ticks,
            resident_bytes,
            disk_read_bytes,
            disk_write_bytes,
        });
        collect_socket_inodes(&dir.join("fd"), &mut socket_inodes);
    }

    counters.socket_count = socket_inodes.len();
    for path in [
        "/proc/net/tcp",
        "/proc/net/tcp6",
        "/proc/net/udp",
        "/proc/net/udp6",
    ] {
        let Ok(table) = fs::read_to_string(path) else {
            continue;
        };
        let (rx_queue, tx_queue) = parse_network_queues(&table, &socket_inodes);
        counters.add_network_sample(rx_queue, tx_queue);
    }
    counters
}

pub(super) fn status_resource_snapshot(
    previous: Option<(StatusResourceCounters, Duration)>,
    current: StatusResourceCounters,
) -> StatusResourceSnapshot {
    let mut snapshot = StatusResourceSnapshot {
        available: current.available,
        process_count: current.process_count,
        runtime_process_count: current.runtime_process_count,
        resident_bytes: current.resident_bytes,
        memory_total_bytes: current.memory_total_bytes,
        disk_read_bytes: current.disk_read_bytes,
        disk_write_bytes: current.disk_write_bytes,
        socket_count: current.socket_count,
        network_rx_queue_bytes: current.network_rx_queue_bytes,
        network_tx_queue_bytes: current.network_tx_queue_bytes,
        ..StatusResourceSnapshot::default()
    };

    if let Some((previous, elapsed)) = previous
        && previous.available
        && current.available
    {
        let system_delta = current
            .system_cpu_ticks
            .saturating_sub(previous.system_cpu_ticks);
        if system_delta > 0 {
            let process_delta = current
                .process_cpu_ticks
                .saturating_sub(previous.process_cpu_ticks);
            snapshot.cpu_percent =
                Some((process_delta as f64 / system_delta as f64 * 100.0).min(100.0));
        }
        let seconds = elapsed.as_secs_f64().max(0.001);
        let read_delta = current
            .disk_read_bytes
            .saturating_sub(previous.disk_read_bytes);
        let write_delta = current
            .disk_write_bytes
            .saturating_sub(previous.disk_write_bytes);
        snapshot.disk_read_bytes_per_second = (read_delta as f64 / seconds) as u64;
        snapshot.disk_write_bytes_per_second = (write_delta as f64 / seconds) as u64;
    }
    snapshot
}

fn collect_socket_inodes(fd_dir: &Path, inodes: &mut HashSet<u64>) {
    let Ok(entries) = fs::read_dir(fd_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(target) = fs::read_link(entry.path()) else {
            continue;
        };
        let Some(target) = target.to_str() else {
            continue;
        };
        if let Some(inode) = socket_inode_target(target) {
            inodes.insert(inode);
        }
    }
}

fn parse_process_cpu_ticks(text: &str) -> Option<u64> {
    let (_, fields) = text.rsplit_once(')')?;
    let mut fields = process_fields(fields).skip(11);
    let user = parse_process_unsigned(fields.next()?)?;
    let system = parse_process_unsigned(fields.next()?)?;
    Some(user.saturating_add(system).min(MAX_PROC_COUNTER))
}

fn parse_system_cpu_ticks(text: &str) -> Option<u64> {
    let fields = text.split('\n').next()?.strip_prefix("cpu")?;
    if !fields.starts_with(is_process_whitespace) {
        return None;
    }
    process_fields(fields)
        .take(8)
        .try_fold(0_u64, |total, field| {
            Some(
                total
                    .saturating_add(parse_process_unsigned(field)?)
                    .min(MAX_PROC_COUNTER),
            )
        })
}

fn proc_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.split('\n').find_map(|line| {
        let (name, value) = line.split_once(':')?;
        (!key.is_empty() && name == key).then_some(value)
    })
}

fn parse_kib_field(text: &str, key: &str) -> Option<u64> {
    let value = parse_process_unsigned(process_fields(proc_field(text, key)?).next()?)?;
    Some(value.saturating_mul(1024).min(MAX_PROC_COUNTER))
}

fn parse_u64_field(text: &str, key: &str) -> Option<u64> {
    parse_process_unsigned(proc_field(text, key)?.trim_matches(is_process_whitespace))
}

fn socket_inode_target(target: &str) -> Option<u64> {
    parse_process_unsigned(target.strip_prefix("socket:[")?.strip_suffix(']')?)
}

fn parse_network_queues(text: &str, inodes: &HashSet<u64>) -> (u64, u64) {
    if inodes.len() > MAX_SOCKET_INODES {
        return (0, 0);
    }
    text.split('\n')
        .skip(1)
        .filter_map(|line| {
            let mut fields = process_fields(line);
            let queues = fields.nth(4)?;
            let inode = parse_process_unsigned(fields.nth(4)?)?;
            if !inodes.contains(&inode) {
                return None;
            }
            let (tx_queue, rx_queue) = queues.split_once(':')?;
            Some((hex_queue(rx_queue)?, hex_queue(tx_queue)?))
        })
        .fold((0_u64, 0_u64), |(rx, tx), (rx_queue, tx_queue)| {
            (
                rx.saturating_add(rx_queue).min(MAX_PROC_COUNTER),
                tx.saturating_add(tx_queue).min(MAX_PROC_COUNTER),
            )
        })
}

fn hex_queue(text: &str) -> Option<u64> {
    if text.is_empty() {
        return None;
    }
    let mut value = 0;
    for digit in text.chars() {
        let digit = u64::from(digit.to_digit(16)?);
        if value > (MAX_PROC_COUNTER - digit) / 16 {
            return Some(MAX_PROC_COUNTER);
        }
        value = value * 16 + digit;
    }
    Some(value)
}

#[cfg(test)]
#[path = "resource_parser_tests.rs"]
mod parser_tests;
