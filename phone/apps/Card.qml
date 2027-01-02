import QtQuick

// Rows on one rounded card, a thin line between them.
Rectangle {
  default property alias rows: column.data
  width: parent ? parent.width : 0
  height: column.height
  radius: Look.radius
  color: Look.card
  Column { id: column; width: parent.width }
}
