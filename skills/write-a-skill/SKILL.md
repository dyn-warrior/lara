---
name: write-a-skill
description: Write a new Lara skill (a SKILL.md folder) that captures a way of editing the person wants to reuse.
---

# Write a skill

A skill is a folder with a `SKILL.md` file. Lara finds skills in three places (later ones win when names clash):

- built into Lara,
- the person's own skills: the `skills` folder in Lara's settings folder (on Windows `%APPDATA%\Lara\skills\<name>\SKILL.md`),
- the project's skills: `<project folder>\.lara\skills\<name>\SKILL.md`.

The file starts with front matter, then the instructions:

```
---
name: short-name-with-dashes
description: One sentence saying when to use it. The model decides from this line alone.
---

# Title
Numbered steps in plain words. Name what to search for with find_commands
rather than guessing command ids. Say what to check with look and what to report.
```

Other files in the folder (reference images, notes, LUTs) are listed when the skill is loaded, so the steps can point to them.

To write one for the person: ask what the routine is (or take it from what you just did together), write the steps, and tell them the exact path to save it to; you cannot write files outside the project yourself. They can then run it with /<name>.
