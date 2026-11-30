package rfix
{
   import flash.net.SharedObject;
   import flash.utils.ByteArray;

   // Tiny synchronous "virtual disk":
   //   app/<name>    read-only files packed in by the patcher (subtitles)
   //   store/<name>  save files; written to a Flash SharedObject, seeded from packed AIR saves
   public class Store
   {
      private static const DELETED:String = "#deleted";
      private static var ready:Boolean = false;
      private static var packed:Object = {};
      private static var so:SharedObject = null;

      private static function init() : void
      {
         if(ready) return;
         ready = true;
         try
         {
            var b:ByteArray = new Pack();
            b.position = 0;
            if(b.length >= 8 && b.readUTFBytes(4) == "RFX1")
            {
               var n:uint = b.readUnsignedInt();
               for(var i:uint = 0; i < n; i++)
               {
                  var name:String = b.readUTF();
                  var len:uint = b.readUnsignedInt();
                  var data:ByteArray = new ByteArray();
                  if(len > 0) b.readBytes(data, 0, len);
                  packed[name] = data;
               }
            }
         }
         catch(e:*)
         {
            trace("[rfix] no pack: " + e);
         }
         try
         {
            so = SharedObject.getLocal("HenryStickminCollection", "/");
         }
         catch(e2:*)
         {
            trace("[rfix] SharedObject unavailable: " + e2);
            so = null;
         }
      }

      private static function soKey(key:String) : String
      {
         return "k_" + key.replace(/[^A-Za-z0-9_]/g, "_");
      }

      public static function exists(key:String) : Boolean
      {
         return read(key) != null;
      }

      public static function read(key:String) : ByteArray
      {
         init();
         if(so != null && key.indexOf("store/") == 0)
         {
            var v:* = so.data[soKey(key)];
            if(v === DELETED) return null;
            if(v is String) return Base64.decode(v);
         }
         var p:ByteArray = packed[key];
         if(p == null) return null;
         var copy:ByteArray = new ByteArray();
         copy.writeBytes(p, 0, p.length);
         copy.position = 0;
         return copy;
      }

      public static function write(key:String, data:ByteArray) : void
      {
         init();
         if(key.indexOf("store/") != 0) return; // app dir is read-only
         if(so == null) return;
         so.data[soKey(key)] = Base64.encode(data);
         flush();
      }

      public static function remove(key:String) : void
      {
         init();
         if(key.indexOf("store/") != 0 || so == null) return;
         so.data[soKey(key)] = DELETED;
         flush();
      }

      private static function flush() : void
      {
         try { so.flush(); } catch(e:*) { trace("[rfix] flush failed: " + e); }
      }
   }
}
