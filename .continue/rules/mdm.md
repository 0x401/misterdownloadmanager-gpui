---
name: Mister Download Manager rules
alwaysApply: true
---

<!-- Made by tools/dev/ai_rules.py from .github/copilot-instructions.md: edit that, then run it. -->

# Rules for AI assistants in this repository

Read and follow [AGENTS.md](../../AGENTS.md) and [CONTRIBUTING.md](../../CONTRIBUTING.md) before
writing anything. In short:

- Follow the AI Rulebook (https://github.com/anefzaoui/ai-rulebook): its Work Rules and Principles always, and the row in
  agents/roles for the job (feature-builder, bug-fixer, translator, docs-writer, ui-designer...).
  Say which row you followed in the pull request (`Rulebook: <row>`).
- Read the AI Rulebook from its source (https://github.com/anefzaoui/ai-rulebook, main branch) at the start of every task, never a
  stale copy; found a better rule, a token or time saving, or a trap it misses? Open a pull
  request to it.
- Any change people can see (one pixel counts) shows screenshots in the pull request's
  description: every changed window and state, before and after, light and dark, German and
  Arabic, the whole window at 1x. No screenshots, no merge.
- A new feature starts with an issue where its design is agreed.
- Run it for real and write `Verified:` and `Not verified:`; every visible text goes through
  `crate::i18n`; clean room: nothing from any other download manager.
