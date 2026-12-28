# Opens the app like a new user would, flips one switch, and checks that it was saved.
# Uses throwaway settings, but registers that copy for Firefox. Run `webfixer.exe --install` afterwards if you use the app on this PC.
# Run: powershell -ExecutionPolicy Bypass -File tests/window.ps1 -exe target\release\webfixer.exe
param([Parameter(Mandatory)] $exe)
$ErrorActionPreference = "Stop"
$exe = (Resolve-Path $exe).Path
$root = Join-Path ([IO.Path]::GetTempPath()) "webfixer-window-$PID"
New-Item -ItemType Directory "$root\roaming", "$root\local" | Out-Null
$env:APPDATA = "$root\roaming"; $env:LOCALAPPDATA = "$root\local"
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$ui = [Windows.Automation.AutomationElement]
function Find-Named($from, $name, $scope) {
  $where = New-Object Windows.Automation.PropertyCondition($ui::NameProperty, $name)
  for ($i = 0; $i -lt 80; $i++) {
    $e = $from.FindFirst($scope, $where)
    if ($e) { return $e }
    if ($app.HasExited) { throw "The app closed with code $($app.ExitCode)" }
    Start-Sleep -Milliseconds 250
  }
  throw "Not found: $name"
}
$app = Start-Process $exe -PassThru
try {
  $window = Find-Named $ui::RootElement "Xenon Web Fixer" "Children"
  $switch = Find-Named $window "Keyboard and device access, Keychron Launcher" "Descendants"
  $pattern = $null
  if ($switch.TryGetCurrentPattern([Windows.Automation.TogglePattern]::Pattern, [ref] $pattern)) { $pattern.Toggle() }
  else { $switch.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke() }
  Start-Sleep 2
  $state = Get-Content -Raw "$root\roaming\WebFixer\state.json" | ConvertFrom-Json
  if (-not $state.sites.'launcher.keychron.com'.hid) { throw "The switch was not saved" }
  "PASS window"
} finally {
  Stop-Process -Id $app.Id -ErrorAction SilentlyContinue
  $app.WaitForExit()
  Remove-Item -Recurse -Force $root
}
