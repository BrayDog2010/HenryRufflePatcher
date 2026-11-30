package rfix
{
   import flash.display.Sprite;
   import flash.display.Stage;

   // What Main sees as a game's "content" before that game file is loaded. Main calls
   // StartFtC / StartCtM on it; we load the real file(s) first, then forward the call.
   public class LazyContent extends Sprite
   {
      private var owner:rfix.Loader;

      public function LazyContent(owner:rfix.Loader)
      {
         super();
         this.owner = owner;
      }

      public function StartFtC(myStage:*, mainScene:*, skipIntro:*) : void
      {
         var o:rfix.Loader = owner;
         LoadingOverlay.show(myStage as Stage);
         o.whenLoaded(function():void
         {
            LoadingOverlay.hide();
            o.content["StartFtC"](myStage,mainScene,skipIntro);
         },LoadingOverlay.hide);
      }

      public function StartCtM(myStage:*, mainScene:*, loaderCtM2:*) : void
      {
         var o:rfix.Loader = owner;
         LoadingOverlay.show(myStage as Stage);
         var start:Function = function():void
         {
            LoadingOverlay.hide();
            o.content["StartCtM"](myStage,mainScene,loaderCtM2);
         };
         o.whenLoaded(function():void
         {
            if(loaderCtM2 is rfix.Loader)
            {
               rfix.Loader(loaderCtM2).whenLoaded(start,LoadingOverlay.hide);
            }
            else
            {
               start();
            }
         },LoadingOverlay.hide);
      }
   }
}
