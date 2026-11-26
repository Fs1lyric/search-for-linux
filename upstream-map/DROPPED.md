# Upstream files with no Linux counterpart

Each is read in full before it's listed here. The reason says what Linux lacks.

- `Substitutions.swift`: WebKitGTK has no text substitution (smart quotes, dashes, Text Replacement) to turn on.
- `Stuck.swift`: WebKitGTK gives no view's web process id, so a stuck process can't be matched to its view.
