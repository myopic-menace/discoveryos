import QtQuick

// A title and what's under it. Anything but the first page has a way back.
Item {
  id: root
  property string title
  property bool inner: true
  default property alias content: column.data
  signal back()
  anchors.fill: parent
  Round { id: backButton; visible: root.inner; x: 6; y: 12; icon: "back"; label: "Back"; onTapped: root.back() }
  Words {
    id: heading
    text: root.title
    x: root.inner ? 54 : Look.edge + 2
    width: parent.width - x - Look.edge
    y: root.inner ? backButton.y + (backButton.height - height) / 2 : 16
    font.pixelSize: root.inner ? 21 : 30
    font.weight: Font.Medium
  }
  Flickable {
    anchors { fill: parent; topMargin: 76 }
    contentHeight: column.height + 24
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    Column { id: column; x: Look.edge; width: parent.width - 2 * Look.edge; spacing: 16 }
  }
}
