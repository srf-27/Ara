using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace Ara.Desktop.Controls;

internal sealed class WrappingDialog(DataTemplate label) : ContentDialog
{
    protected override void OnApplyTemplate()
    {
        base.OnApplyTemplate();
        foreach (var name in new[] { "PrimaryButton", "SecondaryButton", "CloseButton" }) {
            if (GetTemplateChild(name) is Button button) button.ContentTemplate = label;
        }
    }
}
