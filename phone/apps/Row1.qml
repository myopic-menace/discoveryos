import QtQuick

// One line: what it is, what it's at, and where it leads.
Item {
  id: root
  property string title
  property string value
  property string icon
  property color iconColor: Look.ok
  property bool leads: false
  property bool chosen: false
  property bool pickable: false
  property bool first: false
  property string button
  signal tapped()
  width: parent ? parent.width : 0
  height: Look.row
  Accessible.role: Accessible.Button
  Accessible.name: title + (value ? ", " + value : "")
  Rectangle { visible: !root.first; x: 16; width: parent.width - 32; height: 1; color: Look.line }
  Rectangle { anchors.fill: parent; radius: Look.radius; color: Look.text; opacity: area.pressed && area.enabled ? 0.07 : 0 }
  MouseArea { id: area; anchors.fill: parent; enabled: root.leads || root.pickable; onClicked: root.tapped() }
  Glyph { id: mark; visible: root.icon !== ""; name: root.icon; color: root.iconColor; x: 16; anchors.verticalCenter: parent.verticalCenter }
  Words {
    text: root.title
    x: mark.visible ? 52 : 16
    width: end.x - x - 10
    anchors.verticalCenter: parent.verticalCenter
  }
  Row {
    id: end
    anchors { right: parent.right; rightMargin: root.button ? 10 : 14; verticalCenter: parent.verticalCenter }
    spacing: 8
    Words { text: root.value; color: Look.dim; anchors.verticalCenter: parent.verticalCenter }
    Glyph { visible: root.leads; name: "next"; color: Look.dim; size: 20; anchors.verticalCenter: parent.verticalCenter }
    Glyph { visible: root.chosen; name: "check"; color: Look.accent; anchors.verticalCenter: parent.verticalCenter }
    Pill { visible: root.button !== ""; text: root.button; onTapped: root.tapped() }
  }
}
