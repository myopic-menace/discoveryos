import QtQuick

// An icon to press, 48 points wide.
Item {
  id: root
  property string icon
  property string label
  property bool filled: false
  property color color: filled ? Look.inkOnAccent : Look.text
  signal tapped()
  implicitWidth: 48; implicitHeight: 48
  Accessible.role: Accessible.Button
  Accessible.name: label
  Rectangle { anchors.centerIn: parent; width: 42; height: 42; radius: 21; color: root.filled ? Look.accent : Look.text; opacity: root.filled ? (area.pressed ? 0.8 : 1) : area.pressed ? 0.1 : 0 }
  Glyph { anchors.centerIn: parent; name: root.icon; color: root.color; size: 23 }
  MouseArea { id: area; anchors.fill: parent; onClicked: root.tapped() }
}
