# Installs Otherworld on Windows. Run it again to update.
#
#   irm https://github.com/Siernzrange28/otherworld/releases/latest/download/install.ps1 | iex
#
# With options, for scripts and agents:
#
#   & ([scriptblock]::Create((irm <the same address>))) --yes --name Studio
#
#   --no-setup   Only install the program, and ask nothing
#
# All other options go to "otherworld setup", which asks its questions at the end.
#
#   OTHERWORLD_PREFIX     The folder for the program (%LOCALAPPDATA%\Programs\otherworld)
#   OTHERWORLD_BASE_URL   Another place to download from. file:// works too
#
# It ends with 0 when all is done, 1 when it failed (an update is undone then), and 2 when the
# program is installed and setup still needs your answers.

# A block of its own, so that nothing of this stays behind in the window it runs in.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue' # the progress bar makes downloads very slow

    $download = 'https://github.com/Siernzrange28/otherworld/releases/latest/download'
    $file = 'otherworld-windows-x86_64.zip'
    $programs = 'otherworld.exe', 'otherworldw.exe' # the second one has no black window

    $setup = $args -notcontains '--no-setup'
    $options = @($args | Where-Object { $_ -ne '--no-setup' })

    function Get-File([string]$Address, [string]$To) {
        try {
            if ($Address -like 'file://*') {
                Copy-Item -LiteralPath ([uri]$Address).LocalPath -Destination $To
            } else {
                Invoke-WebRequest -UseBasicParsing -Uri $Address -OutFile $To
            }
        } catch {
            throw "I could not download $Address. Nothing was changed. ($($_.Exception.Message))"
        }
    }

    # Run a program quietly. Gives whether it worked, and what it said.
    function Invoke-Quietly([string]$Program, [string[]]$Words) {
        $ErrorActionPreference = 'Continue' # words on the error output are not a failure
        try {
            $said = & $Program @Words 2>&1 | ForEach-Object { "$_" } | Out-String
            [pscustomobject]@{ Ok = ($LASTEXITCODE -eq 0); Said = $said.Trim() }
        } catch { # it does not even start
            [pscustomobject]@{ Ok = $false; Said = "$_" }
        }
    }

    # Move a file, and note it at once. Windows lets nobody replace a program that is open, but it
    # can always be renamed.
    function Move-Noted([string]$From, [string]$To) {
        Move-Item -Force -LiteralPath $From -Destination $To
        $moves.Push(@($From, $To))
    }

    # Stopping it closes its window. A window that was opened by hand comes back by hand.
    function Open-Again([string]$State) {
        $byHand = $State -match '"world_is_open":true' -and
            $State -notmatch '"opens_on_spare_screen":true'
        if ($byHand) { Invoke-Quietly $program @('open') | Out-Null }
    }

    if (-not [Environment]::Is64BitOperatingSystem) {
        throw 'There is no ready program for 32-bit Windows.'
    }
    $base = if ($env:OTHERWORLD_BASE_URL) { $env:OTHERWORLD_BASE_URL.TrimEnd('/') } else { $download }
    if ($base -like '*/OWNER/*') {
        throw 'There is nothing to download yet. ' +
            'Build it from a copy of the repository: cargo build --release'
    }
    $bin = if ($env:OTHERWORLD_PREFIX) { $env:OTHERWORLD_PREFIX } else {
        Join-Path $env:LOCALAPPDATA 'Programs\otherworld'
    }
    $program = Join-Path $bin $programs[0]
    # Windows PowerShell 5.1 does not use TLS 1.2 by itself on older systems.
    [Net.ServicePointManager]::SecurityProtocol =
        [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $own = 'otherworld-' + [guid]::NewGuid().ToString('N')
    $tmp = Join-Path ([IO.Path]::GetTempPath()) $own
    New-Item -ItemType Directory -Path $tmp | Out-Null
    $moves = New-Object System.Collections.Stack
    $before = $null
    $running = $false
    $state = ''
    $code = 1 # until all is done
    try {
        Write-Host "Downloading $file"
        $zip = Join-Path $tmp $file
        $sums = Join-Path $tmp 'SHA256SUMS'
        Get-File "$base/$file" $zip
        Get-File "$base/SHA256SUMS" $sums

        $want = Get-Content -LiteralPath $sums | ForEach-Object {
            $hash, $name = $_ -split '\s+\*?', 2
            if ($name -eq $file) { $hash }
        } | Select-Object -First 1
        if (-not $want) {
            throw "SHA256SUMS says nothing about $file, so I cannot check it. Nothing was changed."
        }
        $got = (Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash
        if ($got -ne $want) { # -ne does not care about capital letters
            throw "$file is not the file that was released: its SHA-256 is wrong. " +
                'Nothing was changed. Try again, and if it stays like this, do not use it.'
        }
        Expand-Archive -LiteralPath $zip -DestinationPath $tmp
        $new = Join-Path $tmp 'otherworld-windows-x86_64'
        $version = Invoke-Quietly (Join-Path $new $programs[0]) @('--version')
        if (-not $version.Ok) {
            throw 'The new program does not run on this computer. Nothing was changed.'
        }

        # Both files are ready in their folder before anything is stopped.
        New-Item -ItemType Directory -Force -Path $bin | Out-Null
        foreach ($name in $programs) {
            $path = Join-Path $bin "$name.new"
            Copy-Item -Force -LiteralPath (Join-Path $new $name) -Destination $path
        }
        if (Test-Path -LiteralPath $program) {
            $look = Invoke-Quietly $program @('--version')
            $before = if ($look.Ok) { $look.Said } else { 'a broken one' }
            $look = Invoke-Quietly $program @('status', '--json')
            $state = $look.Said
            if ($look.Ok) {
                $stop = Invoke-Quietly $program @('stop')
                if (-not $stop.Ok) {
                    throw "The running one does not stop. Nothing was changed. $($stop.Said)"
                }
                $running = $true
            }
        }
        foreach ($name in $programs) {
            $path = Join-Path $bin $name
            if (Test-Path -LiteralPath $path) { Move-Noted $path "$path.old" }
            Move-Noted "$path.new" $path
        }
        if ($running) {
            # Setup with the saved answers: it starts it, and waits until it works.
            $up = Invoke-Quietly $program @('setup', '--yes')
            if (-not $up.Ok) {
                throw "The new version ($($version.Said)) does not start here. $($up.Said)"
            }
            Open-Again $state
        }
        if (-not $before) {
            $moves.Clear() # there is nothing to go back to
            Write-Host "Installed $($version.Said) in $bin"
        } elseif ($before -eq $version.Said) {
            Write-Host "Installed $before again in $bin"
        } else {
            Write-Host "Updated $before to $($version.Said -replace '^otherworld ', '') in $bin"
        }

        if (($env:Path -split [IO.Path]::PathSeparator) -notcontains $bin) {
            Write-Host "`nYour terminal does not look in $bin yet."
            Write-Host 'This changes that, from the next window on:'
            $path = "[Environment]::GetEnvironmentVariable('Path', 'User') + ';$bin'"
            Write-Host "  [Environment]::SetEnvironmentVariable('Path', $path, 'User')`n"
        }
        $hasSettings = (Invoke-Quietly $program @('status', '--json')).Said -match '"set_up":true'
        if (-not $setup) {
            if (-not $hasSettings) { Write-Host "Set it up with: & `"$program`" setup" }
            $code = 0
        } elseif ($hasSettings -and $options.Count -eq 0) {
            if ($running) {
                Write-Host 'It is running again with your settings.'
            } else {
                Write-Host "Your settings are still there. Start it with: & `"$program`" start"
            }
            $code = 0
        } else {
            $ErrorActionPreference = 'Continue' # words on the error output are not a failure
            & $program setup @options
            $code = $LASTEXITCODE
        }
    } finally {
        $good = $code -in 0, 2 # 2: setup only needs answers
        if (-not $good) {
            # Everything back, also when one part of it does not work.
            $ErrorActionPreference = 'Continue'
            $moved = $moves.Count
            $stuck = $false
            while ($moves.Count) {
                $from, $to = $moves.Pop()
                Move-Item -Force -LiteralPath $to -Destination $from
                if (-not $?) { $stuck = $true }
            }
            # On the error output: the last line of the other one is for whoever asked for --json.
            $err = [Console]::Error
            if ($stuck) {
                $err.WriteLine("I could not put everything back. Look for files with .old in $bin")
            } elseif ($running -and (Invoke-Quietly $program @('restart')).Ok) {
                Open-Again $state
                $err.WriteLine('The version from before is back, and it is running.')
            } elseif ($running) {
                $err.WriteLine('The version from before is back, but it does not start.')
                $err.WriteLine("Try: & `"$program`" start")
            } elseif ($before -and $moved) {
                $err.WriteLine('The version from before is back.')
            }
        }
        foreach ($name in $programs) {
            $path = Join-Path $bin $name
            Remove-Item -Force -ErrorAction SilentlyContinue -LiteralPath "$path.new"
            if ($good) { Remove-Item -Force -ErrorAction SilentlyContinue -LiteralPath "$path.old" }
        }
        Remove-Item -Recurse -Force -ErrorAction SilentlyContinue -LiteralPath $tmp
        $global:LASTEXITCODE = $code
    }
} @args

# As a file it gives the result to whoever called it. Typed in a window, "exit" would close that.
if ($PSCommandPath -like '*install.ps1') { exit $LASTEXITCODE }
