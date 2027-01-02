# Installs Doom into ~\.doom\bin and adds it to the path of this user. Nothing needs an administrator.
#
#   irm https://raw.githubusercontent.com/doom-lang/doom/main/install.ps1 | iex
#
# It takes the newest release and checks its SHA-256. If the release has no download for this kind of computer, it builds
# the source of the same version with cargo. When something cannot be loaded or a checksum is wrong, it stops.
# $env:DOOM_VERSION = "0.2.0" picks a version, and $env:DOOM_HOME another folder. Explorer shows the files of Doom with
# their icons afterwards; $env:DOOM_NO_ICONS = "1" leaves that out, and "doom icons --remove" takes it back.

# Doom is installed at this point, whatever happens here.
function Set-DoomIcons($doom) {
    $ErrorActionPreference = "Continue"
    $said = & $doom icons 2>$null
    if ($LASTEXITCODE -eq 0) { $said | Write-Host } else { Write-Host "The icons for its files could not be set. To see why:  doom icons" }
}

function Install-Doom {
    $ErrorActionPreference = "Stop"
    $ProgressPreference = "SilentlyContinue"
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $repo = "https://github.com/doom-lang/doom"
    $root = if ($env:DOOM_HOME) { $env:DOOM_HOME } else { Join-Path $HOME ".doom" }
    $bin = Join-Path $root "bin"
    $work = Join-Path ([IO.Path]::GetTempPath()) ("doom-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $work | Out-Null
    try {
        $version = $env:DOOM_VERSION
        if (-not $version) {
            try {
                $latest = Invoke-RestMethod -UseBasicParsing "https://api.github.com/repos/doom-lang/doom/releases/latest"
                $version = $latest.tag_name -replace "^v", ""
            } catch { $version = "" }
        }
        if (-not $version) { throw "the newest version could not be found. Look at your connection and try again, or set `$env:DOOM_VERSION" }
        # Digits and dots, and perhaps a word such as -beta.1 behind them.
        if ($version -match "\.\." -or $version -notmatch "\A[0-9]+(\.[0-9]+)*(-[0-9A-Za-z][0-9A-Za-z.-]*)?\z") { throw "'$version' is not a version" }
        $name = "doom-$version-x86_64-pc-windows-msvc"
        # The checksums say what a release holds. What is not in them was never there, and what is has to arrive as it is.
        $sums = Join-Path $work "sums"
        try { Invoke-WebRequest -UseBasicParsing "$repo/releases/download/v$version/SHA256SUMS" -OutFile $sums }
        catch { throw "the checksums of version $version could not be loaded, and nothing was installed: $_" }
        # An error page or half a file has no line of a release.
        $all = @(Get-Content $sums | Where-Object { $_ -match ("^[0-9a-fA-F]{64}\s+\*?doom-" + [regex]::Escape($version) + "-") })
        if ($all.Count -eq 0) { throw "the checksums of version $version cannot be read, and nothing was installed" }
        $line = @($all | Where-Object { ($_ -split "\s+")[1] -replace "^\*", "" -ceq "$name.zip" })
        if ($line.Count -gt 1) { throw "the release has two checksums for $name.zip, and nothing was installed" }
        if ($line.Count -eq 1 -and [Environment]::Is64BitOperatingSystem) {
            $zip = Join-Path $work "doom.zip"
            try { Invoke-WebRequest -UseBasicParsing "$repo/releases/download/v$version/$name.zip" -OutFile $zip }
            catch { throw "the download failed, and nothing was installed. Try again: $_" }
            if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $line[0].Substring(0, 64)) { throw "the download is damaged or was changed: its checksum is wrong" }
            Expand-Archive $zip (Join-Path $work "out")
            $program = Join-Path $work "out\$name\doom.exe"
        } else {
            if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -or -not (Get-Command git -ErrorAction SilentlyContinue)) {
                throw "version $version has no download for this kind of computer. To build Doom from source, install git and Rust (https://rustup.rs), and run this again"
            }
            Write-Host "Version $version has no download for this kind of computer. Building from source, which takes about a minute."
            $source = Join-Path $work "source"
            $ErrorActionPreference = "Continue"
            # Never the newest state of the project, which nobody released.
            git clone -q --depth 1 --branch "v$version" $repo $source
            if ($LASTEXITCODE -ne 0) { throw "the source of version $version could not be loaded" }
            Push-Location $source
            try { cargo build --release --locked --quiet } finally { Pop-Location }
            if ($LASTEXITCODE -ne 0) { throw "the build failed. It needs Rust 1.94 or later and the Visual Studio Build Tools" }
            $ErrorActionPreference = "Stop"
            $program = Join-Path $source "target\release\doom.exe"
        }
        if (-not (Test-Path $program)) { throw "the archive does not hold the program" }
        New-Item -ItemType Directory -Force $bin | Out-Null
        # What does not run takes the place of nothing.
        $said = try { & $program --version } catch { "" }
        if ($LASTEXITCODE -ne 0 -or $said -notmatch "^doom ") { throw "the program does not run on this computer, and nothing was installed" }
        Copy-Item -Force $program (Join-Path $bin "doom.exe")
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
        if ($env:DOOM_NO_ICONS -ne "1") { Set-DoomIcons (Join-Path $bin "doom.exe") }
        Write-Host "Next:  doom new hello"
    } finally {
        Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
    }
}

Install-Doom
