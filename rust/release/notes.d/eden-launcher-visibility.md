# Built-in launcher visibility for emulators and direct apps

- Fixed emulators (such as Eden) and other games imported from ROM folders, local game folders, GOG, or Battle.net launching with audio and a running process but no visible window because Rubylight passed `SW_HIDE` in Windows startup info.
- Tracked direct program launches immediately by PID and avoided mangling literal `$` characters in unmodified imported command lines.
