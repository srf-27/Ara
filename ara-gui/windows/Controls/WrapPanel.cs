using System;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;

namespace Ara.Desktop.Controls;

public sealed class WrapPanel : Panel
{
    public double Spacing { get; set; } = 8;

    protected override Size MeasureOverride(Size availableSize) => Layout(availableSize.Width, false);
    protected override Size ArrangeOverride(Size finalSize)
    {
        Layout(finalSize.Width, true);
        return finalSize;
    }

    private Size Layout(double width, bool arrange)
    {
        double x = 0, y = 0, rowHeight = 0, widest = 0;
        var rowStart = 0;
        for (var index = 0; index < Children.Count; index++) {
            var child = Children[index];
            if (child.Visibility == Visibility.Collapsed) continue;
            if (!arrange) child.Measure(new Size(width, double.PositiveInfinity));
            var size = child.DesiredSize;
            if (size.Width == 0 && size.Height == 0) continue;
            var childWidth = Math.Min(size.Width, width);
            if (x > 0 && x + Spacing + childWidth > width) {
                if (arrange) ArrangeRow(rowStart, index, width, y, rowHeight);
                rowStart = index;
                y += rowHeight + Spacing;
                x = rowHeight = 0;
            }
            if (x > 0) x += Spacing;
            x += childWidth;
            rowHeight = Math.Max(rowHeight, size.Height);
            widest = Math.Max(widest, x);
        }
        if (arrange) ArrangeRow(rowStart, Children.Count, width, y, rowHeight);
        return new Size(widest, y + rowHeight);
    }

    private void ArrangeRow(int start, int end, double width, double y, double rowHeight)
    {
        double x = 0;
        for (var index = start; index < end; index++) {
            var child = Children[index];
            if (child.Visibility == Visibility.Collapsed) continue;
            var size = child.DesiredSize;
            if (size.Width == 0 && size.Height == 0) continue;
            if (x > 0) x += Spacing;
            var childWidth = Math.Min(size.Width, width);
            child.Arrange(new Rect(x, y + (rowHeight - size.Height) / 2, childWidth, size.Height));
            x += childWidth;
        }
    }
}
