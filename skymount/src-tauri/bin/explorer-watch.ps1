# SkyMount: watches Explorer copy dialogs and prints their state as JSON lines.
# Args: [interval ms] [parent pid - exit when it is gone]
# Each line: [{"id":..,"title":..,"name":..,"rem":N,"pct":P,"dst":..,"cancel":bool}, ...]
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$A = [System.Windows.Automation.AutomationElement]
$TS = [System.Windows.Automation.TreeScope]
$CT = [System.Windows.Automation.ControlType]
$root = $A::RootElement
$wcond = New-Object System.Windows.Automation.PropertyCondition ($A::ClassNameProperty), "OperationStatusWindow"
$gcond = New-Object System.Windows.Automation.PropertyCondition ($A::ClassNameProperty), "OperationTileDialog"
$expanded = @{}
$interval = 250
if ($args.Count -gt 0) { $interval = [int]$args[0] }
$parent = 0
if ($args.Count -gt 1) { $parent = [int]$args[1] }
while ($true) {
  if ($parent -gt 0 -and -not (Get-Process -Id $parent -ErrorAction SilentlyContinue)) { exit }
  $ops = @()
  try {
    foreach ($w in $root.FindAll($TS::Children, $wcond)) {
      $wid = ($w.GetRuntimeId() -join '.')
      foreach ($g in $w.FindAll($TS::Descendants, $gcond)) {
        $name = ""; $rem = -1; $bytes = -1; $links = @(); $cancel = $false
        foreach ($e in $g.FindAll($TS::Descendants, [System.Windows.Automation.Condition]::TrueCondition)) {
          $c = $e.Current
          if ($c.ClassName -eq 'ShellItemLink' -and $c.ControlType -eq $CT::Text) { $name = $c.Name }
          elseif ($c.ClassName -eq 'ShellItemLink' -and $c.ControlType -eq $CT::Hyperlink) { $links += $c.Name }
          elseif ($c.ClassName -eq 'CheckButton' -and -not $c.IsEnabled) { $cancel = $true }
          elseif ($c.Name -match '^(\d+) \(([\d\s .,]+)\s*(\S)') {
            $rem = [int]$matches[1]
            $num = [double]::Parse(($matches[2] -replace '[\s ]', '' -replace ',', '.'), [Globalization.CultureInfo]::InvariantCulture)
            $mul = switch -regex ($matches[3]) { '^[КKк]' { 1KB } '^[МMм]' { 1MB } '^[ГGг]' { 1GB } '^[ТTт]' { 1TB } default { 1 } }
            $bytes = [int64]($num * $mul)
          }
        }
        $dst = ""
        if ($links.Count -ge 2) { $dst = $links[$links.Count - 1] }
        $title = $g.Current.Name
        $pct = -1
        if ($title -match '(\d+)\s*%\s*$') { $pct = [int]$matches[1] }
        if ($rem -lt 0 -and -not $expanded.ContainsKey($wid)) {
          # Details are hidden ("fewer details"): expand once so the current file is visible.
          $expanded[$wid] = $true
          try {
            $bc = New-Object System.Windows.Automation.PropertyCondition ($A::ClassNameProperty), "DisplayModeButton"
            $b = $w.FindFirst($TS::Descendants, $bc)
            if ($b) { $b.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke() }
          } catch {}
        }
        $ops += [pscustomobject]@{ id = ($g.GetRuntimeId() -join '.'); title = $title; name = $name; rem = $rem; bytes = $bytes; pct = $pct; dst = $dst; cancel = $cancel }
      }
    }
  } catch {}
  [Console]::Out.WriteLine((ConvertTo-Json -Compress -InputObject @($ops)))
  [Console]::Out.Flush()
  Start-Sleep -Milliseconds $interval
}
