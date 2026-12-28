# Music Player

A personal, offline music player in Rust. See `PLAN.md` for the design and `MILESTONES.md` for the milestones.

## Rules

- `./music` points to the user's actual music collection. Never modify it, and don't recommend changes to files within it unless asked.
  - The only exception is `./music/.music-player/`, which the app itself may create and modify. Claude must never change it directly.
- The project is implemented one milestone at a time, as described in `MILESTONES.md`. Don't implement anything unless the user asks for it in the current session.
- Ask for more information rather than making assumptions.
- Python is not installed and not wanted. Don't try to use it. Perl and standard shell tools are available.
- Prefer the edit tools for reading changing files, even if slightly less efficient, because they are easier for the user to read. If editing would be really inefficient for a particular task, ask permission before using a find-and-replace script or similar.
- Only propose a next step if it is an obvious continuation. Otherwise, it is fine to respond with only the answer to the query.
- Never modify or delete files within `.git` manually, including lock files. Only use git commands. If git reports a problem with them, stop and ask.
- Make small, individual commits, rather than changing many files at once.
- Attribute contributions consistently. Every commit Claude contributes to has the model used as both its author and committer, with no `Co-Authored-By` trailer, such as:

  ```
  GIT_COMMITTER_NAME="Claude Opus 5.5" GIT_COMMITTER_EMAIL="noreply@anthropic.com" \
    git commit --author="Claude Opus 5.5 <noreply@anthropic.com>"
  ```

## Code style

- Keep the internals tidy. Implement types and wrappers around libraries where required to achieve this.
- Prefer associated methods and object-oriented design.
- Prefer to do things at compile time wherever easily possible.
- Avoid clones unless required. `Arc` and similar can be used if needed.
- Do not write unsafe code without explicit instruction. The user is allowed to use unsafe code.

## Getting stuck

- If you're having problems with something, stop and ask for help rather than spiralling through attempted fixes. This applies especially to lifetimes and complex trait bounds. The user knows how to code too.
- When asking, show the relevant code, the error, and what has been tried.
