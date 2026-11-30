package rfix
{
   import flash.display.Sprite;
   import flash.display.Stage;
   import flash.filters.DropShadowFilter;
   import flash.text.TextField;
   import flash.text.TextFieldAutoSize;
   import flash.text.TextFormat;
   import flash.text.TextFormatAlign;

   // Dark "Loading..." overlay that also blocks clicks while a game file loads.
   public class LoadingOverlay
   {
      private static var overlay:Sprite = null;

      public static function show(stage:Stage) : void
      {
         if(stage == null || overlay != null)
         {
            return;
         }
         overlay = new Sprite();
         overlay.graphics.beginFill(0,0.6);
         overlay.graphics.drawRect(0,0,1280,720);
         overlay.graphics.endFill();
         var tf:TextField = new TextField();
         var fmt:TextFormat = new TextFormat("Arial",40,16777215,true);
         fmt.align = TextFormatAlign.CENTER;
         tf.defaultTextFormat = fmt;
         tf.selectable = false;
         tf.mouseEnabled = false;
         tf.width = 1280;
         tf.autoSize = TextFieldAutoSize.CENTER;
         tf.text = "Loading...";
         tf.y = 330;
         tf.filters = [new DropShadowFilter(0,0,0,1,6,6,4)];
         overlay.addChild(tf);
         stage.addChild(overlay);
      }

      public static function hide() : void
      {
         if(overlay != null && overlay.parent != null)
         {
            overlay.parent.removeChild(overlay);
         }
         overlay = null;
      }
   }
}
