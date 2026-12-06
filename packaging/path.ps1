param(
    [Parameter(Mandatory = $true)]
    [ValidateSet('Install', 'Uninstall')]
    [string] $Action,
    [Parameter(Mandatory = $true)]
    [string] $InstallDir
)

$ErrorActionPreference = 'Stop'

function Test-PathEntry([string] $Entry, [string] $Directory) {
    $expanded = [Environment]::ExpandEnvironmentVariables($Entry.Trim().Trim('"'))
    return $expanded.TrimEnd('\') -ieq $Directory.TrimEnd('\')
}

function Remove-ManagedPath([string] $PathValue, [string] $Directory) {
    $removed = $false
    $entries = foreach ($entry in ($PathValue -split ';')) {
        if (-not $removed -and (Test-PathEntry $entry $Directory)) {
            $removed = $true
        } else {
            $entry
        }
    }
    return $entries -join ';'
}

if ($MyInvocation.InvocationName -eq '.') {
    return
}

try {
    if ($Action -eq 'Install') {
        $bundledPlugins = Join-Path $InstallDir 'plugins'
        if (Test-Path -LiteralPath $bundledPlugins) {
            $pluginDirectory = Join-Path $env:APPDATA 'comic-suite\Comic Suite\plugins'
            New-Item -ItemType Directory -Force -Path $pluginDirectory | Out-Null
            Copy-Item -Path (Join-Path $bundledPlugins '*') -Destination $pluginDirectory -Recurse -Force
        }
    }

    $envKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
    if ($null -eq $envKey) {
        throw 'Cannot open the user environment registry key.'
    }
    $markerKey = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Software\ComicSuite\Installer')
    if ($null -eq $markerKey) {
        throw 'Cannot open the Comic Suite installer registry key.'
    }
    try {
        $options = [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames
        $value = $envKey.GetValue('Path', $null, $options)
        $kind = if ($null -eq $value) {
            [Microsoft.Win32.RegistryValueKind]::ExpandString
        } else {
            $envKey.GetValueKind('Path')
        }
        if ($kind -notin @([Microsoft.Win32.RegistryValueKind]::String, [Microsoft.Win32.RegistryValueKind]::ExpandString)) {
            throw 'The user PATH registry value is not a string.'
        }
        $path = if ($null -eq $value) { '' } else { [string] $value }
        $managed = [string] $markerKey.GetValue('ManagedPath', '')
        $present = @($path -split ';' | Where-Object { Test-PathEntry $_ $InstallDir }).Count -gt 0

        if ($Action -eq 'Install' -and -not $present) {
            $updated = if ($path -eq '') { $InstallDir } elseif ($path.EndsWith(';')) { $path + $InstallDir } else { $path + ';' + $InstallDir }
            $markerKey.SetValue('ManagedPath', $InstallDir, [Microsoft.Win32.RegistryValueKind]::String)
            try {
                $envKey.SetValue('Path', $updated, $kind)
            } catch {
                $markerKey.DeleteValue('ManagedPath', $false)
                throw
            }
        } elseif ($Action -eq 'Uninstall' -and $managed -ieq $InstallDir) {
            $updated = Remove-ManagedPath $path $InstallDir
            $envKey.SetValue('Path', $updated, $kind)
            $markerKey.DeleteValue('ManagedPath', $false)
        }
    } finally {
        $markerKey.Dispose()
        $envKey.Dispose()
    }
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class ComicSuiteEnvironment {
    [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    public static extern IntPtr SendMessageTimeout(IntPtr window, uint message, UIntPtr wParam,
        string lParam, uint flags, uint timeout, out UIntPtr result);
}
'@
    $result = [UIntPtr]::Zero
    [void] [ComicSuiteEnvironment]::SendMessageTimeout([IntPtr]0xffff, 0x1a, [UIntPtr]::Zero, 'Environment', 2, 5000, [ref] $result)
} catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
