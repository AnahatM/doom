# Installs Doom into ~\.doom\bin and adds it to the path of this user. Nothing needs an administrator.
#
#   irm https://raw.githubusercontent.com/AnahatM/doom/main/install.ps1 | iex
#
# It takes the newest release and checks its SHA-256. If there is none, it builds Doom from source with cargo.
# $env:DOOM_VERSION = "0.1.0" picks a version, and $env:DOOM_HOME another folder.

function Install-Doom {
    $ErrorActionPreference = "Stop"
    $ProgressPreference = "SilentlyContinue"
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $repo = "https://github.com/AnahatM/doom"
    $root = if ($env:DOOM_HOME) { $env:DOOM_HOME } else { Join-Path $HOME ".doom" }
    $bin = Join-Path $root "bin"
    $work = Join-Path ([IO.Path]::GetTempPath()) ("doom-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $work | Out-Null
    try {
        $version = $env:DOOM_VERSION
        if (-not $version) {
            try {
                $latest = Invoke-RestMethod -UseBasicParsing "https://api.github.com/repos/AnahatM/doom/releases/latest"
                $version = $latest.tag_name -replace "^v", ""
            } catch { $version = "" }
        }
        if ($version -and $version -notmatch "^[0-9A-Za-z.-]+$") { throw "'$version' is not a version" }
        $name = "doom-$version-x86_64-pc-windows-msvc"
        $zip = Join-Path $work "doom.zip"
        $found = $false
        if ($version) {
            try { Invoke-WebRequest -UseBasicParsing "$repo/releases/download/v$version/$name.zip" -OutFile $zip; $found = $true } catch { }
        }
        if ($found) {
            $sums = Join-Path $work "sums"
            Invoke-WebRequest -UseBasicParsing "$repo/releases/download/v$version/SHA256SUMS" -OutFile $sums
            $line = Get-Content $sums | Where-Object { ($_ -split "\s+")[1] -replace "^\*", "" -eq "$name.zip" }
            if (-not $line) { throw "the release has no checksum for $name.zip" }
            if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne ($line -split "\s+")[0]) { throw "the download is damaged or was changed: its checksum is wrong" }
            Expand-Archive $zip (Join-Path $work "out")
            $program = Join-Path $work "out\$name\doom.exe"
        } else {
            if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -or -not (Get-Command git -ErrorAction SilentlyContinue)) {
                throw "there is no release yet. To build Doom from source, install git and Rust (https://rustup.rs), and run this again"
            }
            Write-Host "There is no release yet. Building from source, which takes about a minute."
            $source = Join-Path $work "source"
            $ErrorActionPreference = "Continue"
            git clone -q --depth 1 $repo $source
            if ($LASTEXITCODE -ne 0) { throw "the source could not be loaded" }
            Push-Location $source
            try { cargo build --release --locked --quiet } finally { Pop-Location }
            if ($LASTEXITCODE -ne 0) { throw "the build failed. It needs Rust 1.94 or later and the Visual Studio Build Tools" }
            $ErrorActionPreference = "Stop"
            $program = Join-Path $source "target\release\doom.exe"
        }
        if (-not (Test-Path $program)) { throw "the archive does not hold the program" }
        New-Item -ItemType Directory -Force $bin | Out-Null
        Copy-Item -Force $program (Join-Path $bin "doom.exe")
        $said = & (Join-Path $bin "doom.exe") --version
        # Through the registry, because the usual way would replace names such as %USERPROFILE% in the path by their values.
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment", $true)
        try {
            $path = [string]$key.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            if (($path -split ";") -notcontains $bin) {
                $key.SetValue("Path", ((@($path -split ";") + $bin | Where-Object { $_ }) -join ";"), [Microsoft.Win32.RegistryValueKind]::ExpandString)
                # Tells programs that start from now on, which writing to the registry does not.
                [Environment]::SetEnvironmentVariable("DOOM_INSTALLED", $null, "User")
            }
        } finally { $key.Close() }
        if (($env:Path -split ";") -notcontains $bin) { $env:Path += ";$bin" }
        Write-Host "Installed $said in $bin"
        Write-Host "Next:  doom new hello"
    } finally {
        Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
    }
}

Install-Doom
