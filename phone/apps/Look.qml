pragma Singleton
import QtQuick
import Quickshell

// Duskfall on the phone: the same colors as phone/theme/duskfall/colors.toml.
Singleton {
  readonly property color bg: "#03081a"
  readonly property color card: "#151c2e"
  readonly property color line: "#222a3e"
  readonly property color text: "#f4f6fa"
  readonly property color dim: "#aeb6cc"
  readonly property color accent: "#b4c0ff"
  readonly property color inkOnAccent: "#0b1122"
  readonly property color mine: "#3a4876"
  readonly property color ok: "#9fffe6"
  readonly property color bad: "#ffb0c8"
  readonly property string font: "Jost"
  readonly property int edge: 18
  readonly property int row: 60
  readonly property int radius: 20
}
