-- Dotfiles like .env are what we most often need to open, and they are usually
-- gitignored too, so showing only hidden files would still leave them out.
-- Show both in the explorer and in the file pickers.
-- Git status (<leader>gs) and Git Diff (<leader>gd) put the diff below the
-- file list, nearly as wide as the editor: beside it, or at the stacked
-- layout's default half width, a diff is too narrow and every line wraps.
local wide_stacked = { preset = "vertical", layout = { width = 0.9 } }

return {
  "folke/snacks.nvim",
  opts = {
    picker = {
      sources = {
        explorer = { hidden = true, ignored = true },
        files = { hidden = true, ignored = true },
        git_status = { layout = wide_stacked },
        git_diff = { layout = wide_stacked },
      },
    },
  },
}
