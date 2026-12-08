#!/usr/bin/env bash
# portable_timeout SECONDS COMMAND...: runs COMMAND and stops it after
# SECONDS, exiting 124 then, as GNU timeout does. macOS ships no `timeout`
# (Homebrew's coreutils adds it, as `gtimeout` or `timeout`): without one,
# perl, which every macOS and Linux has, does the same.

portable_timeout() {
  if command -v timeout >/dev/null 2>&1; then
    timeout "$@"
  elif command -v gtimeout >/dev/null 2>&1; then
    gtimeout "$@"
  else
    portable_timeout_perl "$@"
  fi
}

portable_timeout_perl() {
  perl -e '
    my $seconds = shift;
    my $child = fork;
    die "fork: $!\n" unless defined $child;
    if ($child == 0) { exec @ARGV or exit 127 }
    local $SIG{ALRM} = sub { kill "TERM", $child; waitpid $child, 0; exit 124 };
    alarm $seconds;
    waitpid $child, 0;
    exit($? & 127 ? 128 + ($? & 127) : $? >> 8);
  ' "$@"
}
