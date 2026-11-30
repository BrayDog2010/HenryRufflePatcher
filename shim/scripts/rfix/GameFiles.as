package rfix
{
   import flash.display.Stage;
   import flash.events.Event;
   import flash.events.IOErrorEvent;
   import flash.system.ApplicationDomain;
   import flash.system.LoaderContext;
   import flash.utils.ByteArray;
   import flash.utils.getDefinitionByName;
   import flash.utils.setTimeout;

   // Breaking the Bank, Escaping the Prison, Stealing the Diamond and Infiltrating
   // the Airship are stored inside Henry.swf as packed data (rfix.GameBtB etc.), so
   // Ruffle doesn't build them at startup. Main.StartBtB/... call deferIfNeeded()
   // first: if that game isn't built yet, we build it (loadBytes) and then call the
   // start function again.
   public class GameFiles
   {
      private static var loaded:Object = {};
      private static var loading:Object = {};

      public static function deferIfNeeded(key:String, main:*, start:Function, arg:*) : Boolean
      {
         if(loaded[key])
         {
            return false;
         }
         if(loading[key])
         {
            return true; // already loading (double click)
         }
         var stage:Stage = null;
         try
         {
            stage = main.stage;
         }
         catch(e:*)
         {
         }
         LoadingOverlay.show(stage);
         trace("[rfix] building " + key + " on demand");
         var l:flash.display.Loader = new flash.display.Loader();
         loading[key] = l;
         l.contentLoaderInfo.addEventListener(Event.COMPLETE,function(e:Event):void
         {
            loaded[key] = true;
            LoadingOverlay.hide();
            start(arg);
         });
         l.contentLoaderInfo.addEventListener(IOErrorEvent.IO_ERROR,function(e:IOErrorEvent):void
         {
            trace("[rfix] couldn't build " + key + ": " + e.text);
            delete loading[key];
            LoadingOverlay.hide();
         });
         var ctx:LoaderContext = new LoaderContext(false,ApplicationDomain.currentDomain,null);
         try
         {
            ctx["allowCodeImport"] = true;
         }
         catch(e2:*)
         {
         }
         var bytes:ByteArray = null;
         try
         {
            var cls:Class = getDefinitionByName(key) as Class;
            bytes = new cls() as ByteArray;
         }
         catch(e3:*)
         {
            trace("[rfix] no packed data for " + key + ": " + e3);
         }
         if(bytes == null || bytes.length == 0)
         {
            delete loading[key];
            LoadingOverlay.hide();
            return true;
         }
         l.loadBytes(bytes,ctx);
         return true;
      }

      // Test switch for the patcher's author: start Ruffle with -PrfixAutoStart=BtB
      // (or EtP, StD, ItA, FtC, CtM) to start that game a few seconds after the menu.
      public static function autoStartFromFlashvars() : void
      {
         setTimeout(function():void
         {
            try
            {
               var scene:* = getDefinitionByName("com.innersloth.henry.MainScene").instance;
               var main:* = getDefinitionByName("com.innersloth.henry.Main").instance;
               var game:String = main.loaderInfo.parameters["rfixAutoStart"];
               if(game == null || game == "")
               {
                  return;
               }
               trace("[rfix] auto-start " + game);
               if(game == "CtM")
               {
                  scene["StartCtM"]();
               }
               else
               {
                  scene["Start" + game](true);
               }
            }
            catch(e:*)
            {
               trace("[rfix] auto-start failed: " + e);
            }
         },4000);
      }
   }
}
