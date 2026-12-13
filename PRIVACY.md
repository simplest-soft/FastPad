# Lightpad Privacy Policy

Effective date: 13 December 2026

This policy explains what information Lightpad, a text editor for Windows published by
Simplest Soft, handles and where it is kept. It applies to every edition of Lightpad: the
installer (MSI), the Microsoft Store / MSIX package and the portable zip.

## Summary

- Lightpad does not collect, transmit, sell or share any personal information.
- Lightpad makes no network connections of its own. There is no telemetry, analytics,
  advertising, crash reporting, update check or user account.
- Everything Lightpad stores stays on your computer, in a folder you control.

## Information Lightpad does not collect

Simplest Soft receives no information from Lightpad. The app does not send your documents,
file names, settings, usage statistics, device identifiers, location or any other data to
Simplest Soft or to anyone else.

## Information stored on your computer

To restore your work after a restart or a crash, Lightpad saves the following on your own
computer only:

| What | Why |
| --- | --- |
| Settings (`settings.json`) | Your preferences, such as theme, font and keyboard shortcuts. |
| Session | The files you have open (their paths), their order, caret position, selection, scroll position, encoding and language, so they reopen as you left them. |
| Recovery data | The text of tabs with unsaved changes, so it is not lost if Windows or Lightpad closes unexpectedly. |
| Closed-tab history | The most recently closed tabs (50 by default), including unsaved text, so you can reopen them. You can limit or turn this off with the `closed_tab_history` and `remember_closed_tabs` settings. |
| Crash log (`crash.log`) | Only written if Lightpad itself fails: the time, the version and technical details of the error, to help you report the problem. It stays on your computer unless you choose to share it. |

This data is kept in `%APPDATA%\Lightpad`, or, for the portable edition, in the `data` folder
next to `lightpad.exe`. It is not encrypted beyond the protection Windows gives your user
account and files. You can view or delete it at any time; deleting the folder removes
everything Lightpad has stored. Uninstalling Lightpad keeps this folder so your work is not
lost; delete it yourself to remove it.

Installing Lightpad also writes a few Windows settings for your user account, such as the
"Edit with Lightpad" Explorer menu entry, shortcuts and the install location. They contain no
personal information and are removed when you uninstall.

## When Lightpad interacts with other programs

Lightpad only does the following when you ask it to:

- **Links:** when you click a web or email link in the Markdown preview, Lightpad hands it to
  your default browser or email program. What happens next is governed by that program and
  the website you visit.
- **Clipboard:** text is placed on or read from the Windows clipboard only when you copy, cut
  or paste.
- **External formatters:** if you configure an external formatting tool in the settings,
  Lightpad runs that program on your computer and passes it the text being formatted. That
  program is chosen by you and is not part of Lightpad.
- **File Explorer:** "Open Containing Folder" opens the folder in File Explorer.

## Third parties

Lightpad contains no third-party analytics or advertising code. If you download Lightpad from
the Microsoft Store or another website, that service may collect information under its own
privacy policy. Windows itself may collect diagnostic data according to your Windows privacy
settings and Microsoft's privacy statement; Lightpad has no control over this.

## Children

Lightpad collects no personal information from anyone, including children.

## Changes to this policy

If Lightpad ever starts handling information differently, this policy will be updated before
that version is released, and the effective date above will change.

## Contact

Questions about this policy: <simplest.support@gmail.com>.
