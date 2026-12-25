> **Old spec (moved here 2026-12-04).** Superseded by [smart-checklists-done-sections.md](smart-checklists-done-sections.md), itself superseded by [features/checklist-widget.md](../features/checklist-widget.md).

#stickler #spec
# Smart Checklists

A new option in settings: enable smart checklists. With smart checklists, stickler recognizes blocks of consecutive checklist lines as "Checklist Groups" and treats them specially. When a checklist item is checked, it is moved to the end of the Checklist Group and hidden in a "Done" section.
- The Done section isn't created until at least one checklist item is checked.
- When an item is checked, its children are also recursively checked. This can't be turned off while Smart Checklists is enabled.
- The Done section is collapsible, and is created collapsed by default.
- You can expand a Done section and uncheck the items in it.
	- When you uncheck an item from the Done section, it's moved out of the Done section. If it was a top-level item, it becomes the last item in the Checklist Group.
	- You can also select text from the checked items and copy it, but you can't otherwise edit anything in the Done section.
	- You can't reorder items in the Done section.
- You can't move the Done section relative to the checklist group or the rest of the note.
- If the entire Checklist Group is repositioned as one, the Done section comes with it.
- The Done section has a Collapse chevron on the left and three-dots menu icon on the right. Both are hidden when the Done section isn't being hovered.
	- The Three-dots menu has two items:
		- Uncheck all items
		- Delete checked items
- When a checklist item is checked, and it has an unchecked parent checklist item, a copy of the parent checklist item is created in the Done section. It is shown as unchecked, but has the same opacity as checked items while displaying in the Done section.
	- If the original is changed, the copy also changes to match.
	- Unchecked parent copies can be checked from the done section. This removes them from wherever they were in the Checklist group so that they only exist in the Done section.
- If checklist items are indented under non-checklist text, each group of checklist items is an indented Checklist Group with its own Done section. Done sections have the same indentation as the highest level checklist item of their Checklist Group.
- If a Checklist group becomes interrupted by non-checklist lines, it splits into two checklist groups. The second group keeps the Done section.
- If two Checklist Groups have their intervening non-checklist lines removed and become consecutive, they merge into one Checklist Group. Their Done sections merge into one Done section.
- If all the items in a Checklist Group are checked, the remaining Done section becomes an independent object that can be repositioned relative to the rest of the note.
