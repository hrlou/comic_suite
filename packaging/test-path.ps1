$ErrorActionPreference = 'Stop'
. "$PSScriptRoot\path.ps1" -Action Install -InstallDir 'C:\Comic Suite'

foreach ($test in @(
    @{ Path = 'C:\a;C:\Comic Suite;C:\b'; Expected = 'C:\a;C:\b' },
    @{ Path = 'C:\a;;C:\Comic Suite;'; Expected = 'C:\a;;' },
    @{ Path = 'C:\Comic Suite;C:\Comic Suite'; Expected = 'C:\Comic Suite' },
    @{ Path = 'C:\a;C:\b'; Expected = 'C:\a;C:\b' }
)) {
    $actual = Remove-ManagedPath $test.Path 'C:\Comic Suite'
    if ($actual -cne $test.Expected) {
        throw "Expected [$($test.Expected)], got [$actual]"
    }
}
if (-not (Test-PathEntry '"C:\Comic Suite\"' 'c:\comic suite')) {
    throw 'Quoted, case-insensitive PATH comparison failed.'
}
Write-Output 'PATH helper tests passed.'
