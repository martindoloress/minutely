# Minutely

A bot-free meeting notes app. The full MVP scope, stack decisions and milestones are in [docs/scope.md](docs/scope.md). Read it before starting work.

Start with milestone 1: the capture spike (CLI). `notes start` / `notes stop` writes `me.wav` and `others.wav`, then runs whisper.cpp and prints a merged Me/Others transcript.
