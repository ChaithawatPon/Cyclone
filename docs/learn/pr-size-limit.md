# PR size limit

CI `pr-rules` fails a PR over 1200 changed lines. Check `git diff --numstat main...HEAD` before opening the PR, and split a large feature (engine first, then UI). A size exception (`pr-batch-ok: <reason>` in the PR body) needs the owner's yes.
