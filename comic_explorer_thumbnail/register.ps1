param(
    [switch]$Unregister,
    [string]$DllPath = (Join-Path $PSScriptRoot '..\target\release\comic_explorer_thumbnail.dll')
)

$ErrorActionPreference = 'Stop'
$classId = '{9B7A44D3-1271-4FA2-A644-A8E1CD8D7417}'
$handlerId = '{E357FCCD-A995-4576-B01F-234630154E96}'
$classPath = "Software\Classes\CLSID\$classId"
$extensions = @('.cbz', '.cb7')
$user = [Microsoft.Win32.Registry]::CurrentUser

if ($Unregister) {
    $class = $user.OpenSubKey($classPath)
    if (-not $class) {
        Write-Host 'Comic Suite thumbnail provider is not registered for the current user.'
        return
    }
    $name = $class.GetValue('')
    $server = $class.OpenSubKey('InprocServer32')
    $registeredDll = if ($server) { $server.GetValue(''); $server.Close() } else { $null }
    $class.Close()
    if ($name -ne 'Comic Suite CBZ Thumbnail Provider') {
        throw 'The COM class registration does not belong to Comic Suite; it was not removed.'
    }
    if ($PSBoundParameters.ContainsKey('DllPath') -and
        $registeredDll -ine [System.IO.Path]::GetFullPath($DllPath)) {
        Write-Host 'The registered thumbnail provider belongs to another installation; it was not removed.'
        return
    }
    foreach ($extension in $extensions) {
        $handlerPath = "Software\Classes\$extension\shellex\$handlerId"
        $handler = $user.OpenSubKey($handlerPath)
        if ($handler) {
            $value = $handler.GetValue('')
            $handler.Close()
            if ($value -ne $classId) {
                Write-Host "The current-user $extension handler belongs to another provider; it was not removed."
            } else {
                $user.DeleteSubKey($handlerPath)
            }
        }
    }
    $user.DeleteSubKeyTree($classPath)
    Write-Host 'Comic Suite thumbnail provider unregistered for the current user.'
    return
}

$resolvedDll = (Resolve-Path -LiteralPath $DllPath).Path
if (-not [System.IO.File]::Exists($resolvedDll)) {
    throw "DLL not found: $resolvedDll"
}
foreach ($extension in $extensions) {
    $existing = [Microsoft.Win32.Registry]::ClassesRoot.OpenSubKey("$extension\shellex\$handlerId")
    if ($existing) {
        $value = $existing.GetValue('')
        $existing.Close()
        if ($value -and $value -ne $classId) {
            throw "A $extension thumbnail provider is already registered ($value); it was not replaced."
        }
    }
}
$existingClass = $user.OpenSubKey($classPath)
if ($existingClass) {
    $name = $existingClass.GetValue('')
    $server = $existingClass.OpenSubKey('InprocServer32')
    $registeredDll = if ($server) { $server.GetValue(''); $server.Close() } else { $null }
    $existingClass.Close()
    if ($name -ne 'Comic Suite CBZ Thumbnail Provider') {
        throw 'The COM class ID is already registered to another provider.'
    }
    if ($registeredDll -and $registeredDll -ine $resolvedDll) {
        throw "Comic Suite's thumbnail provider is already registered from another location ($registeredDll); it was not replaced."
    }
}

$class = $user.CreateSubKey($classPath)
$class.SetValue('', 'Comic Suite CBZ Thumbnail Provider')
$class.Close()
$server = $user.CreateSubKey("$classPath\InprocServer32")
$server.SetValue('', $resolvedDll)
$server.SetValue('ThreadingModel', 'Apartment')
$server.Close()
foreach ($extension in $extensions) {
    $handler = $user.CreateSubKey("Software\Classes\$extension\shellex\$handlerId")
    $handler.SetValue('', $classId)
    $handler.Close()
}
Write-Host "Registered $resolvedDll for current-user CBZ and CB7 thumbnails."
Write-Host 'Explorer may continue showing cached thumbnails until they are refreshed.'
