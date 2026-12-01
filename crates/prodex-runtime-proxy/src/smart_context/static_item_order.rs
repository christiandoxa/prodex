use super::SmartContextStableStaticContextItem;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ItemOrderKey {
    Instructions,
    System,
    Developer,
    Input { index: u64, role: InputRole },
    Other,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum InputRole {
    System,
    Developer,
}

fn static_item_order_key(id: &str) -> ItemOrderKey {
    match id {
        "instructions" => ItemOrderKey::Instructions,
        "system" => ItemOrderKey::System,
        "developer" => ItemOrderKey::Developer,
        _ => parse_input_slot(id).unwrap_or(ItemOrderKey::Other),
    }
}

fn parse_input_slot(id: &str) -> Option<ItemOrderKey> {
    let (index, role) = id.strip_prefix("input[")?.split_once("].")?;
    let index = index.parse::<u64>().ok()?;
    let role = match role {
        "system" => InputRole::System,
        "developer" => InputRole::Developer,
        _ => return None,
    };
    Some(ItemOrderKey::Input { index, role })
}

pub(super) fn selected_static_context_indices(
    items: &[SmartContextStableStaticContextItem],
    maximum_items: usize,
) -> Vec<usize> {
    let mut indices: Vec<_> = (0..items.len()).collect();
    // Exact ties retain the first source items.
    indices.sort_by_key(|&index| {
        let item = &items[index];
        (
            static_item_order_key(&item.id),
            item.id.as_str(),
            item.content_hash.as_str(),
            item.byte_len,
            item.canonical_text.as_str(),
        )
    });
    indices.truncate(maximum_items);
    indices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_context_item_order_matches_expected_values() {
        let items = [
            ("README.md", "readme", 1, "readme"),
            ("input[10].developer", "input-10", 8, "developer ten"),
            ("developer", "developer", 9, "developer"),
            ("input[2].system", "input-2", 8, "system two"),
            ("system", "system", 6, "system"),
            ("instructions", "instructions", 12, "instructions"),
            (
                "input[2].developer",
                "input-2-developer",
                13,
                "developer two",
            ),
            ("input[02].system", "input-02", 9, "zero padded"),
            ("input[0002].system", "input-0002", 10, "more zeroes"),
            ("input[+2].system", "input-plus-2", 11, "plus index"),
            ("input[0].system", "input-0", 7, "system zero"),
            ("input[+].system", "invalid-plus", 13, "invalid plus"),
            (
                "input[+x].system",
                "invalid-plus-text",
                18,
                "invalid plus text",
            ),
            (
                "input[-2].system",
                "invalid-negative",
                17,
                "invalid negative",
            ),
            ("input[2].other", "invalid-role", 13, "invalid role"),
            ("input[2x].system", "invalid-digit", 13, "invalid digit"),
            ("éclair.md", "unicode-e", 10, "accented id"),
            ("猫.md", "unicode-cat", 7, "CJK id"),
        ]
        .map(|(id, content_hash, byte_len, canonical_text)| {
            SmartContextStableStaticContextItem {
                id: id.to_string(),
                content_hash: content_hash.to_string(),
                byte_len,
                canonical_text: canonical_text.to_string(),
            }
        });
        let expected = [
            ("instructions", "instructions"),
            ("system", "system"),
            ("developer", "developer"),
            ("input[0].system", "input-0"),
            ("input[+2].system", "input-plus-2"),
            ("input[0002].system", "input-0002"),
            ("input[02].system", "input-02"),
            ("input[2].system", "input-2"),
            ("input[2].developer", "input-2-developer"),
            ("input[10].developer", "input-10"),
            ("README.md", "readme"),
            ("input[+].system", "invalid-plus"),
            ("input[+x].system", "invalid-plus-text"),
            ("input[-2].system", "invalid-negative"),
            ("input[2].other", "invalid-role"),
            ("input[2x].system", "invalid-digit"),
            ("éclair.md", "unicode-e"),
            ("猫.md", "unicode-cat"),
        ];
        let selected = selected_static_context_indices(&items, items.len());
        let planned = selected
            .iter()
            .map(|index| {
                (
                    items[*index].id.as_str(),
                    items[*index].content_hash.as_str(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(planned, expected);
    }

    #[test]
    fn static_context_item_order_uses_hash_length_and_text_tiebreakers() {
        let items = [
            ("same.md", "hash-b", 1, "a"),
            ("same.md", "hash-a", 4, "z"),
            ("same.md", "hash-a", 3, "z"),
            ("same.md", "hash-a", 3, "a"),
        ]
        .map(|(id, content_hash, byte_len, canonical_text)| {
            SmartContextStableStaticContextItem {
                id: id.to_string(),
                content_hash: content_hash.to_string(),
                byte_len,
                canonical_text: canonical_text.to_string(),
            }
        });

        let selected = selected_static_context_indices(&items, items.len());
        assert_eq!(
            selected
                .iter()
                .map(|index| (
                    items[*index].content_hash.as_str(),
                    items[*index].byte_len,
                    items[*index].canonical_text.as_str()
                ))
                .collect::<Vec<_>>(),
            [
                ("hash-a", 3, "a"),
                ("hash-a", 3, "z"),
                ("hash-a", 4, "z"),
                ("hash-b", 1, "a"),
            ]
        );
    }

    #[test]
    fn static_context_item_order_handles_input_index_extremes_and_exact_ties() {
        let item = |id: String| SmartContextStableStaticContextItem {
            id,
            content_hash: "same-hash".to_string(),
            byte_len: 9,
            canonical_text: "same text".to_string(),
        };
        let max_index = u64::MAX.to_string();
        let max_id = format!("input[{max_index}].system");
        let max_plus_id = format!("input[+{max_index}].system");
        let max_padded_id = format!("input[000{max_index}].system");
        let overflow_id = format!("input[{max_index}0].system");
        let overflow_plus_id = format!("input[+{max_index}0].system");
        let marker = item("README.md".to_string());
        let max_item = item(max_id);
        let max_plus_item = item(max_plus_id);
        let max_padded_item = item(max_padded_id);
        let overflow_item = item(overflow_id);
        let overflow_plus_item = item(overflow_plus_id);
        let invalid_plus_item = item("input[+x].system".to_string());
        let invalid_negative_item = item("input[-1].system".to_string());
        let invalid_role_item = item("input[2].other".to_string());

        for (earlier, later) in [
            (&max_item, &marker),
            (&max_plus_item, &max_item),
            (&max_padded_item, &max_item),
            (&marker, &overflow_item),
            (&marker, &overflow_plus_item),
            (&marker, &invalid_plus_item),
            (&marker, &invalid_negative_item),
            (&marker, &invalid_role_item),
        ] {
            let pair = [(*earlier).clone(), (*later).clone()];
            assert_eq!(selected_static_context_indices(&pair, 2), [0, 1]);
        }

        let ties = [marker.clone(), marker];
        assert_eq!(selected_static_context_indices(&ties, 1), [0]);
        assert_eq!(selected_static_context_indices(&ties, 2), [0, 1]);
    }
}
