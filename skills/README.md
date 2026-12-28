# Mewl agent skill

The `mewl` skill teaches coding agents to author, validate, and generate Mule applications with the Mewl CLI. The package is [`mewl/`](mewl/SKILL.md). Install the Mewl CLI separately and make sure `mewl --version` works in the agent’s terminal. See the [Mewl installation guide](../README.md#standalone-cli).

## Set up a project

Run one of these commands from your Mule project.

```sh
mewl . --codex   # .agents/skills/mewl/
mewl . --claude  # .claude/skills/mewl/
```

`--codex` and its alias `--agents` create a project-local `AGENTS.md` that points to the skill when there is no existing agent guide. The flags can be combined, work with batch initialization, and preserve existing guides and skill files.

## Copy it manually

Copy the entire `skills/mewl` directory, including `references/`, to the appropriate location in the Mule project. Use one location per agent to avoid duplicate entries.

| Agent | Project skill location |
| --- | --- |
| Codex | `.agents/skills/mewl/` · [Codex skills](https://developers.openai.com/codex/skills/) |
| Claude Code | `.claude/skills/mewl/` · [Claude Code skills](https://code.claude.com/docs/en/skills) |
| Cline | `.cline/skills/mewl/` · [Cline skills](https://docs.cline.bot/customization/skills) |
| Mistral Vibe | `.vibe/skills/mewl/` · [Mistral Vibe project skills](https://github.com/mistralai/mistral-vibe/tree/main/.vibe/skills) |
| GitHub Copilot | `.github/skills/mewl/` · [Copilot skills](https://docs.github.com/en/copilot/concepts/agents/about-agent-skills) |
| Other agents | Use the agent’s documented skill directory or ask it to read `skills/mewl/SKILL.md` in the project. |

For example, run this from the Mewl repository after replacing `/path/to/mule-project` with your project directory.

```sh
mkdir -p /path/to/mule-project/.agents/skills/mewl
cp -R skills/mewl/. /path/to/mule-project/.agents/skills/mewl/
```

Start a new agent session in the Mule project and try this prompt.

> Use the Mewl skill to add an endpoint to this project. Inspect the existing API contract and connector models first, then validate the `.mewl` file and review the generated diff.

For agents without skill discovery, keep the package at `skills/mewl/` and include `Read and follow skills/mewl/SKILL.md for Mule changes` in your project instructions or prompt.

To update an installed skill, review and copy the latest files from this repository.
