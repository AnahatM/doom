-- Icons in file trees and pickers, if nvim-web-devicons or mini.icons is there. They need a Nerd Font.
local sword, seal, list, key = "󰓥", "󰑺", "󱁻", "󰌆"
local by_ending = { doom = sword, doomed = seal, deployed = seal, doompack = seal, doomkey = key, ["doomkey.pub"] = key }
local by_name = { Doomfile = list, Deployfile = list }

-- After the start, so that the setup of these plugins came first. What somebody chose there stays.
local function register()
  -- The lime of the logo cannot be read on a light ground.
  local light = vim.o.background == "light"
  local found, devicons = pcall(require, "nvim-web-devicons")
  if found then
    local set = {}
    for name, icon in pairs(vim.tbl_extend("error", by_ending, by_name)) do
      -- It looks names up in lower case.
      name = name:lower()
      if not devicons.get_icons()[name] then
        local colour, cterm = light and "#2f8034" or "#b4ff00", light and "28" or "154"
        set[name] = { icon = icon, color = colour, cterm_color = cterm, name = "Doom" .. name:gsub("%W", "") }
      end
    end
    devicons.set_icon(set)
  end
  -- This one exists only after its setup.
  if _G.MiniIcons then
    vim.api.nvim_set_hl(0, "DoomIcon", { default = true, fg = light and "#2f8034" or "#b4ff00", ctermfg = light and 28 or 154 })
    local function entries(icons)
      return vim.tbl_map(function(icon) return { glyph = icon, hl = "DoomIcon" } end, icons)
    end
    local ours = { extension = entries(by_ending), file = entries(by_name) }
    _G.MiniIcons.setup(vim.tbl_deep_extend("force", ours, _G.MiniIcons.config))
  end
end

if vim.v.vim_did_enter == 1 then
  register()
else
  vim.api.nvim_create_autocmd("VimEnter", { once = true, callback = register })
end
