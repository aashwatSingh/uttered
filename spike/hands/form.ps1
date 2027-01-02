# A plain WinForms window whose title says what happened to it.
Add-Type -AssemblyName System.Windows.Forms
$f = New-Object Windows.Forms.Form
$f.Text = 'hands form'; $f.Width = 700; $f.Height = 560; $f.StartPosition = 'Manual'; $f.Left = 40; $f.Top = 40
function add($type, $x, $y, $w, $text, $name) {
  $c = New-Object "Windows.Forms.$type"; $c.Left = $x; $c.Top = $y; $c.Width = $w
  if ($text) { $c.Text = $text }; if ($name) { $c.AccessibleName = $name }; $f.Controls.Add($c); $c
}
$script:n = 0
$b = add Button 20 20 120 'Press me'; $b.Add_Click({ $script:n++; $f.Text = "hands form - pressed $($script:n)" })
$c = add CheckBox 20 60 150 'Agree terms'; $c.Add_CheckedChanged({ $f.Text = "hands form - check $($c.Checked)" })
$r = add RadioButton 20 90 150 'Choice B'; $r.Add_CheckedChanged({ $f.Text = "hands form - radio $($r.Checked)" })
$cb = add ComboBox 20 130 160 $null 'Colour'; $cb.DropDownStyle = 'DropDownList'; [void]$cb.Items.AddRange(@('Red','Green','Blue'))
$t = add TextBox 20 170 200 $null 'Search box'; $t.Add_TextChanged({ $f.Text = "hands form - typed $($t.Text)" })
$l = add ListBox 250 20 180 $null 'Things'; $l.Height = 150; 1..100 | ForEach-Object { [void]$l.Items.Add("Item $_") }
$l.Add_SelectedIndexChanged({ $f.Text = "hands form - list $($l.SelectedItem)" })
$d = add Button 20 220 120 'Open dialog'; $d.Add_Click({ [void][Windows.Forms.MessageBox]::Show('a question', 'hands dialog') })
$h = add Button 160 220 120 'Hang a while'; $h.Add_Click({ $f.Text = 'hands form - hanging'; Start-Sleep 8; $f.Text = 'hands form - back' })
$rb = add Button 300 220 120 'Rebuild'; $rb.Add_Click({
  $f.Controls.Remove($script:fresh); $script:fresh = add Button 20 300 120 'Fresh button'; $f.Text = "hands form - rebuilt $((Get-Random))" })
$script:fresh = add Button 20 300 120 'Fresh button'
[Windows.Forms.Application]::Run($f)
