# Makes the package that lets WinFinite read notifications, and signs it with a certificate that is
# good for nothing else: its key can't be copied and is deleted again right here.
param(
    [Parameter(Mandatory)] [string] $Version,
    [Parameter(Mandatory)] [string] $Out,
    [datetime] $Until = (Get-Date).AddYears(2)
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
if ($env:GITHUB_ACTIONS -ne 'true') {
    throw 'This script makes a certificate. Run it only on disposable virtual machines.'
}

$kit = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin" -Directory |
    Where-Object { (Test-Path "$_\x64\makeappx.exe") -and (Test-Path "$_\x64\signtool.exe") } |
    Sort-Object { [version] $_.Name } | Select-Object -Last 1
if (-not $kit) { throw 'The Windows SDK is missing.' }

# The largest picture in the icon, which is a PNG file.
function Get-Logo($Icon) {
    $bytes = [IO.File]::ReadAllBytes($Icon)
    $entry = 6 + 16 * ([BitConverter]::ToUInt16($bytes, 4) - 1)
    $size, $start = [BitConverter]::ToUInt32($bytes, $entry + 8), [BitConverter]::ToUInt32($bytes, $entry + 12)
    , $bytes[$start..($start + $size - 1)]
}

$content = "$Out\content"
$package, $certificate = "$Out\WinFinite.msix", "$Out\WinFinite.cer"
Remove-Item $Out -Recurse -Force -ErrorAction Ignore
New-Item -ItemType Directory $content | Out-Null
$manifest = [xml](Get-Content "$PSScriptRoot\package\AppxManifest.xml" -Raw)
$manifest.Package.Identity.Version = "$Version.0"
$manifest.Save("$((Resolve-Path $content).Path)\AppxManifest.xml")
[IO.File]::WriteAllBytes("$((Resolve-Path $content).Path)\logo.png", (Get-Logo "$PSScriptRoot\..\assets\winfinite.ico"))
# Without /nv it would look for the program inside.
& "$kit\x64\makeappx.exe" pack /nv /o /d $content /p $package
if ($LASTEXITCODE) { throw 'The package could not be made.' }
Remove-Item $content -Recurse

$signer = New-SelfSignedCertificate -Type Custom -Subject $manifest.Package.Identity.Publisher -NotAfter $Until `
    -KeyAlgorithm RSA -KeyLength 3072 -HashAlgorithm SHA256 -KeyUsage DigitalSignature -KeyExportPolicy NonExportable `
    -Provider 'Microsoft Software Key Storage Provider' -CertStoreLocation Cert:\CurrentUser\My `
    -TextExtension '2.5.29.37={critical}{text}1.3.6.1.5.5.7.3.3', '2.5.29.19={critical}{text}ca=false'
$mine = "Cert:\CurrentUser\My\$($signer.Thumbprint)"
$key = [Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPrivateKey($signer).Key
$name, $provider, $file = $key.KeyName, $key.Provider, "$env:APPDATA\Microsoft\Crypto\Keys\$($key.UniqueName)"
$key.Dispose()
try {
    if (-not (Test-Path $file)) { throw 'The key is somewhere else than expected.' }
    & "$kit\x64\signtool.exe" sign /fd SHA256 /sha1 $signer.Thumbprint /s My $package
    if ($LASTEXITCODE) { throw 'The package could not be signed.' }
    Export-Certificate -Cert $signer -FilePath $certificate | Out-Null
} finally {
    Remove-Item $mine -DeleteKey
}

if ((Test-Path $file) -or (Test-Path $mine) -or [Security.Cryptography.CngKey]::Exists($name, $provider)) {
    throw 'The key is still there.'
}
$again = "$Out\again.msix"
Copy-Item $package $again
& "$kit\x64\signtool.exe" sign /fd SHA256 /sha1 $signer.Thumbprint /s My $again 2>&1 | Out-Null
if ($LASTEXITCODE -eq 0) { throw 'It can still sign.' }
Remove-Item $again
Write-Host "Signed $package. The key of certificate $($signer.Thumbprint) is gone."
