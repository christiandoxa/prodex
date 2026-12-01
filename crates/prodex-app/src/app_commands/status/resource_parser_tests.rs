use super::*;

#[test]
fn proc_parsers_extract_cpu_memory_and_disk_counters() {
    assert_eq!(
        parse_process_cpu_ticks("123 (prodex worker) S 1 2 3 4 5 6 7 8 9 10 120 30 0 0 0"),
        Some(150)
    );
    assert_eq!(
        parse_process_cpu_ticks(
            "123 (prodex) worker) S 1 2 3 4 5 6 7 8 9 10 9223372036854775807 1"
        ),
        Some(MAX_PROC_COUNTER)
    );
    assert_eq!(
        parse_system_cpu_ticks("cpu\x0b1\t2 3 4 5 6 7 8 trailing\ncpu0 1"),
        Some(36)
    );
    assert_eq!(parse_system_cpu_ticks("cpu "), Some(0));
    assert_eq!(parse_system_cpu_ticks("cpu +1"), None);
    assert_eq!(
        parse_kib_field("VmRSS: 2048 kB\n", "VmRSS"),
        Some(2_097_152)
    );
    assert_eq!(
        parse_kib_field("VmRSS:\x0b9223372036854775807 kB", "VmRSS"),
        Some(MAX_PROC_COUNTER)
    );
    assert_eq!(
        parse_u64_field("read_bytes: 123\nwrite_bytes: 456\x0b\r\n", "write_bytes"),
        Some(456)
    );
    assert_eq!(
        parse_u64_field("read_bytes: 42 trailing\nread_bytes: 9", "read_bytes"),
        None
    );
}

#[test]
fn socket_target_requires_exact_proc_syntax() {
    assert_eq!(socket_inode_target("socket:[0042]"), Some(42));
    assert_eq!(socket_inode_target("socket:[+42]"), None);
    assert_eq!(socket_inode_target("socket:[42] trailing"), None);
    assert_eq!(socket_inode_target("pipe:[42]"), None);
}

#[test]
fn network_queues_filter_inodes_and_saturate_proc_totals() {
    let table = concat!(
        "sl local_address rem_address st tx_queue:rx_queue tr tm->when retrnsmt uid timeout inode\n",
        "0: 0100007F:1F90 00000000:0000 0A 00000010:00000020 00:00000000 00000000 1000 0 42\n",
        "1: 0100007F:1F91 00000000:0000 0A 00000100:00000200 00:00000000 00000000 1000 0 99\n",
    );
    assert_eq!(
        parse_network_queues(table, &HashSet::from([42])),
        (0x20, 0x10)
    );
    let oversized = (0..=MAX_SOCKET_INODES as u64).collect();
    assert_eq!(parse_network_queues(table, &oversized), (0, 0));

    let table = "header\n0: x y z 8000000000000000x:2 0 0 0 0 42\n1: x y z 1:3 0 0 0 0 42";
    assert_eq!(
        parse_network_queues(table, &HashSet::from([42])),
        (5, MAX_PROC_COUNTER)
    );
}

#[test]
fn counter_aggregation_saturates_across_processes_and_network_tables() {
    let mut counters = StatusResourceCounters {
        process_cpu_ticks: 10,
        resident_bytes: 20,
        disk_read_bytes: u64::MAX,
        disk_write_bytes: 40,
        network_rx_queue_bytes: 3,
        network_tx_queue_bytes: 4,
        ..StatusResourceCounters::default()
    };
    counters.add_process_sample(ProcessCounterSample {
        cpu_ticks: 5,
        resident_bytes: 7,
        disk_read_bytes: 1,
        disk_write_bytes: 2,
    });
    counters.add_network_sample(u64::MAX, 6);
    assert_eq!(
        counters,
        StatusResourceCounters {
            process_cpu_ticks: 15,
            resident_bytes: 27,
            disk_read_bytes: u64::MAX,
            disk_write_bytes: 42,
            network_rx_queue_bytes: u64::MAX,
            network_tx_queue_bytes: 10,
            ..StatusResourceCounters::default()
        }
    );
}
