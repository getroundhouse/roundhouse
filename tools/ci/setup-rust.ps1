$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

# The rustup preset adds Cargo to PATH when the disk mounts.
if (!$env:CARGO_HOME) {
    $env:CARGO_HOME = Join-Path $HOME '.cargo'
    Join-Path $env:CARGO_HOME 'bin' >> $env:GITHUB_PATH
}

$rustup = Join-Path $env:CARGO_HOME 'bin/rustup.exe'
if (!(Test-Path -LiteralPath $rustup)) {
    & 'C:\ProgramData\CI-Bootstrap\rustup-init.exe' -y --no-modify-path --profile minimal --default-toolchain none
}
& $rustup toolchain install --no-self-update
