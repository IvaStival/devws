# The system monitor (system.yml): btop here, lazydocker below.
# devws's scripts need bash 4 or later (mapfile, read -i); macOS ships 3.2.
brew "bash"
brew "btop"
brew "fd"
brew "fzf"
# GitHub workspaces: the repo list, PRs and their states (github_repo.sh).
brew "gh"
brew "git"
brew "glow"
brew "lazydocker"
brew "neovim"
brew "ripgrep"
brew "tmux"
brew "tmuxinator"
brew "tree"
brew "tree-sitter-cli"
brew "uv"
brew "zsh"
# Codex compresses finished session logs (token_cache.pl reads them).
brew "zstd"

if OS.mac?
  # Clickable agent alerts (agent_status.sh).
  brew "terminal-notifier"
  cask "font-jetbrains-mono-nerd-font"
end
