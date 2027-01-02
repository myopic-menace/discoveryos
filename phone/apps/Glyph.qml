import QtQuick
import QtQuick.Shapes

// One line-drawn icon, 24 units wide.
Item {
  id: root
  property string name
  property color color: Look.text
  property real size: 24
  implicitWidth: size; implicitHeight: size
  readonly property var paths: ({
    back: "M15 5l-7 7 7 7", next: "M9 5l7 7-7 7", check: "M4 12.5l5.5 5.5L20 7", up: "M12 19V5M6 11l6-6 6 6",
    stop: "M8 8h8v8H8z", pencil: "M4 20l1-4.5L16.5 4a2 2 0 0 1 2.9 0l.6.6a2 2 0 0 1 0 2.9L8.5 19z",
    pc: "M4 5h16v11H4zM9 20h6M12 16v4", warn: "M12 4l9 16H3zM12 10v5M12 17.4v.2"
  })
  Shape {
    width: 24; height: 24
    scale: root.size / 24; transformOrigin: Item.TopLeft
    preferredRendererType: Shape.CurveRenderer
    ShapePath {
      strokeColor: root.color; strokeWidth: 1.8; fillColor: "transparent"
      capStyle: ShapePath.RoundCap; joinStyle: ShapePath.RoundJoin
      PathSvg { path: root.paths[root.name] || "" }
    }
  }
}
