vim.bo.commentstring = "// %s"
vim.bo.expandtab = true
vim.bo.shiftwidth = 4

-- One server for each package. It reads source, runs none of it and writes nothing.
if vim.fn.executable("doom") == 1 then
  vim.lsp.start({
    name = "doom",
    cmd = { "doom", "lsp" },
    root_dir = vim.fs.root(0, "Doomfile") or vim.fs.dirname(vim.api.nvim_buf_get_name(0)),
  })
end
