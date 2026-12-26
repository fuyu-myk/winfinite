# Fills the screen with stripes and colours, so that transparency and blur are visible.
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$form = New-Object Windows.Forms.Form -Property @{
    Text = 'Backdrop'; FormBorderStyle = 'None'; WindowState = 'Maximized'; ShowInTaskbar = $false
}
$form.add_Paint({
    param($sender, $event)
    $colors = 'Crimson', 'Gold', 'SeaGreen', 'RoyalBlue', 'White', 'Black'
    foreach ($index in 0..60) {
        $brush = New-Object Drawing.SolidBrush ([Drawing.Color]::FromName($colors[$index % $colors.Count]))
        $event.Graphics.FillRectangle($brush, $index * 40, 0, 40, $sender.Height)
        $brush.Dispose()
    }
})
[Windows.Forms.Application]::Run($form)
