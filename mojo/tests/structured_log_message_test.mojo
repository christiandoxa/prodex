from std.memory.alloc import alloc, dealloc, Layout
from log_semantics import prodex_mojo_structured_log_message_field_policy_v1, prodex_mojo_structured_log_field_policy_v1


def main() raises:
    var ws = alloc(Layout[Int64](count=5))
    var written = ws.unsafe_ptr()
    var meta = UInt(Int(written))
    assert prodex_mojo_structured_log_field_policy_v1(1, 0, 0, 0, 0, meta) == 0
    assert written[] == 0
    assert prodex_mojo_structured_log_message_field_policy_v1(1, 0, 0, 0, 0, meta) == 0
    assert written[] == 1
    var bad = StringSlice("bad key")
    assert prodex_mojo_structured_log_message_field_policy_v1(1, UInt(Int(bad.unsafe_ptr())), 7, 0, 0, meta) == 0
    assert written[] == 1
    dealloc(ws^)
