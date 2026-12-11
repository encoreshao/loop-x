## This issue spans several projects

The issue declares that the fix also changes other projects. There is one issue (in `<home>`, the project this prompt is about) and one branch name for all of them: each project gets its own merge request from its own branch of that same name.

The projects, besides `<home>`:

<projects>

Read their checkouts to plan (Read, Grep and Glob work there), but do not edit, create or delete any file in them, and do not run `loopx worktree new` for them. Do step 5 for `<home>` only. The loop creates each other project's worktree on the same branch after your plan is written, and fills in its `work_dir` and `branch`.

Plan the whole change across every project, then add two keys to the plan JSON:

- `"contract"`: what the projects must agree on, exactly: endpoints, request and response fields with their types, file formats, queue names, environment variables. Every coder sees it and must not change it. Write "none" only when the projects share nothing.
- `"repos"`: one entry per project, `<home>` included, each with the same keys as the plan itself for that project's part: `{"alias": "<alias>", "depends_on": ["<aliases whose change this one builds on>"], "steps": [...], "files": [...], "acceptance_criteria": [{"id": "AC1", "statement": "...", "test": "..."}], "commands": {"install": "", "lint": "", "test": "<required>"}, "conventions": [...], "risks": [...]}`. Choose each project's commands from its own checkout. A project that needs no change gets `{"alias": "<alias>", "steps": [], "reason": "<why not>"}`.

The top-level `steps`, `acceptance_criteria` and `commands` repeat the `<home>` entry, so the plan stays valid for `<home>` alone. Order `depends_on` so a project that provides something (an endpoint, a field) is coded before one that uses it.
