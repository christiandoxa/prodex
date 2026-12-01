#[path = "optional_tools_policy/agents_block_render.rs"]
mod agents_block_render;
pub use agents_block_render::{AgentsBlockOperation, AgentsBlockRender, agents_block_render};

#[path = "optional_tools_policy/agents_reference.rs"]
mod agents_reference;
pub use agents_reference::{AgentsReferenceUpdate, agents_reference_update};

#[path = "optional_tools_policy/marked_blocks.rs"]
mod marked_blocks;
pub use marked_blocks::{MarkedBlockStripError, strip_marked_instruction_blocks};
