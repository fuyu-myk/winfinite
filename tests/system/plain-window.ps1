# A window that never takes the keyboard. `-Owner` makes it belong to the desktop.
param([string] $Title, [int] $X, [string] $Color, [switch] $Keep)
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -ReferencedAssemblies System.Windows.Forms, System.Windows.Forms.Primitives, System.Drawing.Primitives, System.ComponentModel.Primitives, System.Runtime.InteropServices -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Windows.Forms;
public class Plain : Form {
    public bool Keep;
    [StructLayout(LayoutKind.Sequential)] struct Pos { public IntPtr Window, After; public int X, Y, Width, Height; public uint Flags; }
    protected override bool ShowWithoutActivation { get { return true; } }
    protected override CreateParams CreateParams { get { var p = base.CreateParams; p.ExStyle |= 0x08000080; return p; } }
    protected override void WndProc(ref Message m) {
        if (Keep && m.Msg == 0x46) {
            var pos = Marshal.PtrToStructure<Pos>(m.LParam);
            pos.After = new IntPtr(1);
            pos.Flags &= ~4u;
            Marshal.StructureToPtr(pos, m.LParam, false);
        }
        base.WndProc(ref m);
    }
}
"@
$form = New-Object Plain -Property @{
    Text = $Title; FormBorderStyle = 'None'; StartPosition = 'Manual'; ShowInTaskbar = $false
    Location = (New-Object Drawing.Point $X, 80); Size = (New-Object Drawing.Size 160, 120)
    BackColor = [Drawing.Color]::FromName($Color); Keep = $Keep
}
[Windows.Forms.Application]::Run($form)
