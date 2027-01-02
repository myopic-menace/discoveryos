import QtQuick

Rectangle {
  id: root
  property string text
  property bool quiet: false
  signal tapped()
  implicitWidth: words.implicitWidth + 40; implicitHeight: 44
  radius: height / 2
  color: quiet ? Look.card : Look.accent
  opacity: !enabled ? 0.45 : area.pressed ? 0.8 : 1
  Accessible.role: Accessible.Button
  Accessible.name: text
  Words { id: words; anchors.centerIn: parent; text: root.text; font.weight: Font.Medium; color: root.quiet ? Look.text : Look.inkOnAccent }
  MouseArea { id: area; anchors.fill: parent; onClicked: root.tapped() }
}
